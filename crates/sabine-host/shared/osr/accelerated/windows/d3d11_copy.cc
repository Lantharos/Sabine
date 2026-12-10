// ☢️ WARNING: RADIOACTIVE WINDOWS SLOP BELOW ☢️
//
// CEF owns an accelerated-paint texture only until its callback returns. This
// module opens that texture on the same DXGI adapter, copies it into a Sabine-
// owned D3D12 shareable resource through D3D11, waits for an ordered D3D11
// fence, and retains the copied slot until the compositor acknowledges it.
// Seemingly redundant COM interfaces and handle transitions enforce those
// ownership and ordering rules. Some of it may look unnecessary. Unfortunately,
// Windows disagrees.
//
// If it works, assume there is a reason.

#include "osr/accelerated/windows/d3d11_copy.h"

#include <d3d11.h>
#include <d3d11_1.h>
#include <d3d11_4.h>
#include <d3d12.h>
#include <dcomp.h>
#include <dxgi.h>
#include <dxgi1_3.h>
#include <dxgi1_4.h>
#include <wrl/client.h>

#include <chrono>
#include <cstdio>
#include <map>
#include <memory>

#include "osr/accelerated/slot_ring.h"
#include "osr/accelerated/windows/source_cache.h"

namespace sabine_osr {
namespace {

using Microsoft::WRL::ComPtr;

constexpr std::chrono::milliseconds kGpuFenceTimeout{1000};

struct D3d11Context {
  ~D3d11Context() {
    if (fence_event) {
      CloseHandle(fence_event);
    }
  }

  LUID luid{};
  ComPtr<IDXGIFactory4> factory;
  ComPtr<ID3D11Device1> device;
  ComPtr<ID3D11DeviceContext4> context;
  ComPtr<ID3D11Fence> fence;
  HANDLE fence_event = nullptr;
  uint64_t fence_value = 0;
  ComPtr<ID3D12Device> device12;
};

struct DirectSwapchain {
  DirectSwapchain() = default;
  DirectSwapchain(const DirectSwapchain&) = delete;
  DirectSwapchain& operator=(const DirectSwapchain&) = delete;
  ~DirectSwapchain() { Reset(); }

  ComPtr<IDXGISwapChain1> swapchain;
  HANDLE surface_handle = nullptr;
  uint64_t surface_id = 0;
  UINT width = 0;
  UINT height = 0;
  DXGI_FORMAT format = DXGI_FORMAT_UNKNOWN;
  bool transparent = false;

  void Reset() {
    swapchain.Reset();
    if (surface_handle) {
      CloseHandle(surface_handle);
      surface_handle = nullptr;
    }
    surface_id = 0;
    width = 0;
    height = 0;
    format = DXGI_FORMAT_UNKNOWN;
    transparent = false;
  }
};

struct OwnedSharedSlot : RingSlot {
  OwnedSharedSlot() = default;
  OwnedSharedSlot(const OwnedSharedSlot&) = delete;
  OwnedSharedSlot& operator=(const OwnedSharedSlot&) = delete;
  ~OwnedSharedSlot() { Reset(); }

  ComPtr<ID3D11Texture2D> texture;
  ComPtr<ID3D12Resource> resource12;
  HANDLE shared_handle = nullptr;
  UINT width = 0;
  UINT height = 0;
  DXGI_FORMAT format = DXGI_FORMAT_UNKNOWN;

  void Reset() {
    texture.Reset();
    resource12.Reset();
    if (shared_handle) {
      CloseHandle(shared_handle);
      shared_handle = nullptr;
    }
    width = 0;
    height = 0;
    format = DXGI_FORMAT_UNKNOWN;
    resource_id = 0;
    in_use = false;
    token = 0;
    stale = {};
    frame_width = 0;
    frame_height = 0;
  }
};

using SurfaceSlots = SurfaceRing<OwnedSharedSlot, SourceCache>;

std::unique_ptr<D3d11Context> g_d3d11;
SlotRings<OwnedSharedSlot, SourceCache> g_surfaces;
std::map<int, DirectSwapchain> g_direct_swapchains;
uint64_t g_next_direct_surface_id = 0;

void LogFailure(const char* what, HRESULT hr) {
  std::fprintf(stderr, "Sabine CEF: %s (hr=0x%08lx)\n", what,
               static_cast<unsigned long>(hr));
}

bool SharedResourceAdapter(HANDLE shared_resource,
                           ComPtr<IDXGIFactory4>* factory,
                           LUID* luid) {
  HRESULT hr =
      CreateDXGIFactory1(IID_PPV_ARGS(factory->ReleaseAndGetAddressOf()));
  if (SUCCEEDED(hr)) {
    hr = (*factory)->GetSharedResourceAdapterLuid(shared_resource, luid);
  }
  if (FAILED(hr)) {
    LogFailure("could not identify shared texture adapter", hr);
    return false;
  }
  return true;
}

bool CreateCopyFence(ID3D11Device5* device, D3d11Context* context) {
  const HRESULT hr = device->CreateFence(0, D3D11_FENCE_FLAG_NONE,
                                         IID_PPV_ARGS(&context->fence));
  if (FAILED(hr)) {
    LogFailure("could not create the D3D11 copy fence", hr);
    return false;
  }
  context->fence_event = CreateEventW(nullptr, FALSE, FALSE, nullptr);
  return context->fence_event != nullptr;
}

std::unique_ptr<D3d11Context> CreateContext(HANDLE shared_resource) {
  ComPtr<IDXGIFactory4> factory;
  LUID luid{};
  if (!SharedResourceAdapter(shared_resource, &factory, &luid)) {
    return nullptr;
  }
  ComPtr<IDXGIAdapter> adapter;
  HRESULT hr = factory->EnumAdapterByLuid(luid, IID_PPV_ARGS(&adapter));
  if (FAILED(hr)) {
    LogFailure("could not open shared texture adapter", hr);
    return nullptr;
  }
  D3D_FEATURE_LEVEL feature_levels[] = {
      D3D_FEATURE_LEVEL_11_1,
      D3D_FEATURE_LEVEL_11_0,
  };
  ComPtr<ID3D11Device> device;
  ComPtr<ID3D11DeviceContext> context;
  hr = D3D11CreateDevice(adapter.Get(), D3D_DRIVER_TYPE_UNKNOWN, nullptr,
                         D3D11_CREATE_DEVICE_BGRA_SUPPORT, feature_levels,
                         ARRAYSIZE(feature_levels), D3D11_SDK_VERSION, &device,
                         nullptr, &context);
  if (hr == E_INVALIDARG) {
    hr = D3D11CreateDevice(adapter.Get(), D3D_DRIVER_TYPE_UNKNOWN, nullptr,
                           D3D11_CREATE_DEVICE_BGRA_SUPPORT, &feature_levels[1],
                           1, D3D11_SDK_VERSION, &device, nullptr, &context);
  }
  if (FAILED(hr)) {
    std::fprintf(stderr,
                 "Sabine CEF: D3D11 device creation failed on adapter %ld,%lu "
                 "(hr=0x%08lx)\n",
                 static_cast<long>(luid.HighPart),
                 static_cast<unsigned long>(luid.LowPart),
                 static_cast<unsigned long>(hr));
    return nullptr;
  }
  auto result = std::make_unique<D3d11Context>();
  result->luid = luid;
  result->factory = std::move(factory);
  ComPtr<ID3D11Device5> device5;
  if (FAILED(hr = device.As(&result->device)) ||
      FAILED(hr = device.As(&device5)) ||
      FAILED(hr = context.As(&result->context))) {
    LogFailure("D3D11 fence support is unavailable", hr);
    return nullptr;
  }
  if (!CreateCopyFence(device5.Get(), result.get())) {
    return nullptr;
  }
  return result;
}

bool EnsureDevice12() {
  if (!g_d3d11) {
    return false;
  }
  if (g_d3d11->device12) {
    return true;
  }
  ComPtr<IDXGIDevice> dxgi_device;
  ComPtr<IDXGIAdapter> device_adapter;
  HRESULT hr = g_d3d11->device.As(&dxgi_device);
  if (SUCCEEDED(hr)) {
    hr = dxgi_device->GetAdapter(&device_adapter);
  }
  if (SUCCEEDED(hr)) {
    hr = D3D12CreateDevice(device_adapter.Get(), D3D_FEATURE_LEVEL_11_0,
                           IID_PPV_ARGS(&g_d3d11->device12));
  }
  if (FAILED(hr)) {
    LogFailure("could not create the D3D12 copy device", hr);
    return false;
  }
  return true;
}

// Waits until the fence reaches `value`. The event is auto-reset and may
// still carry the signal of an earlier wait that timed out, so the fence's
// completed value decides, not the event.
bool WaitForFence(uint64_t value) {
  const auto deadline = std::chrono::steady_clock::now() + kGpuFenceTimeout;
  for (;;) {
    const uint64_t completed = g_d3d11->fence->GetCompletedValue();
    if (completed == UINT64_MAX) {
      return false;
    }
    if (completed >= value) {
      return true;
    }
    const auto remaining = std::chrono::ceil<std::chrono::milliseconds>(
                               deadline - std::chrono::steady_clock::now())
                               .count();
    if (remaining <= 0 || FAILED(g_d3d11->fence->SetEventOnCompletion(
                              value, g_d3d11->fence_event))) {
      return false;
    }
    WaitForSingleObject(g_d3d11->fence_event, static_cast<DWORD>(remaining));
  }
}

DXGI_FORMAT TypelessFormat(DXGI_FORMAT format) {
  return format == DXGI_FORMAT_B8G8R8A8_UNORM ? DXGI_FORMAT_B8G8R8A8_TYPELESS
                                              : DXGI_FORMAT_R8G8B8A8_TYPELESS;
}

bool EnsureOwnedSharedSlot(OwnedSharedSlot* slot,
                           UINT frame_width,
                           UINT frame_height,
                           DXGI_FORMAT format,
                           std::vector<uint64_t>* retired) {
  const UINT width = TextureExtent(slot->width, frame_width);
  const UINT height = TextureExtent(slot->height, frame_height);
  if (slot->texture && slot->width == width && slot->height == height &&
      slot->format == format) {
    return true;
  }
  if (slot->resource_id != 0) {
    retired->push_back(slot->resource_id);
  }
  slot->Reset();
  if (!EnsureDevice12()) {
    return false;
  }

  D3D12_HEAP_PROPERTIES heap{};
  heap.Type = D3D12_HEAP_TYPE_DEFAULT;
  heap.CreationNodeMask = 1;
  heap.VisibleNodeMask = 1;
  D3D12_RESOURCE_DESC desc{};
  desc.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
  desc.Width = static_cast<UINT64>(width);
  desc.Height = static_cast<UINT>(height);
  desc.DepthOrArraySize = 1;
  desc.MipLevels = 1;
  desc.Format = TypelessFormat(format);
  desc.SampleDesc.Count = 1;
  desc.Layout = D3D12_TEXTURE_LAYOUT_UNKNOWN;
  desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET |
               D3D12_RESOURCE_FLAG_ALLOW_SIMULTANEOUS_ACCESS;

  HRESULT hr = g_d3d11->device12->CreateCommittedResource(
      &heap, D3D12_HEAP_FLAG_SHARED, &desc, D3D12_RESOURCE_STATE_COMMON,
      nullptr, IID_PPV_ARGS(&slot->resource12));
  if (FAILED(hr)) {
    LogFailure("failed to create owned D3D12 shared texture", hr);
    return false;
  }
  hr = g_d3d11->device12->CreateSharedHandle(slot->resource12.Get(), nullptr,
                                             GENERIC_ALL, nullptr,
                                             &slot->shared_handle);
  if (FAILED(hr)) {
    LogFailure("failed to export owned D3D11 shared handle", hr);
    slot->Reset();
    return false;
  }
  // Windows quirk: the D3D12 resource is the exported owner, while this D3D11
  // view exists solely so the copy can consume CEF's D3D11 texture.
  hr = g_d3d11->device->OpenSharedResource1(slot->shared_handle,
                                            IID_PPV_ARGS(&slot->texture));
  if (FAILED(hr)) {
    LogFailure("failed to open owned D3D12 texture in D3D11", hr);
    slot->Reset();
    return false;
  }
  slot->width = width;
  slot->height = height;
  slot->format = format;
  slot->resource_id = g_surfaces.NewResourceId();
  return true;
}

// CEF's texture goes back to Chromium's pool when the paint callback
// returns, and Chromium's next draw into it waits for nothing of ours: CEF
// removes the keyed mutex and Chromium fences only its own devices. So the
// copy has finished reading before the callback returns. `lost` reports a
// copy that never finished.
bool CopyIntoSlot(ID3D11Texture2D* source,
                  const D3D11_TEXTURE2D_DESC& source_desc,
                  OwnedSharedSlot* slot,
                  AccelD3d11CopiedFrame* out,
                  bool* lost) {
  if (!EnsureOwnedSharedSlot(slot, source_desc.Width, source_desc.Height,
                             source_desc.Format, &out->retired_resource_ids)) {
    return false;
  }
  const int width = static_cast<int>(source_desc.Width);
  const int height = static_cast<int>(source_desc.Height);
  slot->Hold(width, height);
  const DamageRegion region = slot->stale.Within(width, height);
  if (!region.empty()) {
    for (const PixelRegion& rect : region) {
      const D3D11_BOX box{static_cast<UINT>(rect.x),
                          static_cast<UINT>(rect.y),
                          0,
                          static_cast<UINT>(rect.x + rect.width),
                          static_cast<UINT>(rect.y + rect.height),
                          1};
      g_d3d11->context->CopySubresourceRegion(slot->texture.Get(), 0, box.left,
                                              box.top, 0, source, 0, &box);
    }
    const uint64_t value = ++g_d3d11->fence_value;
    if (FAILED(g_d3d11->context->Signal(g_d3d11->fence.Get(), value))) {
      return false;
    }
    g_d3d11->context->Flush();
    if (!WaitForFence(value)) {
      *lost = true;
      return false;
    }
  }
  out->slot_token = g_surfaces.Claim(*slot);
  out->shared_handle = slot->shared_handle;
  out->resource_id = slot->resource_id;
  out->width = source_desc.Width;
  out->height = source_desc.Height;
  out->texture_width = slot->width;
  out->texture_height = slot->height;
  return true;
}

// The copy device stops working when its adapter is reset or removed, and
// Chromium moves to another adapter when the window does. Either way, every
// slot made on the old device goes with it.
bool ContextIsStale(HANDLE cef_shared_handle) {
  if (FAILED(g_d3d11->device->GetDeviceRemovedReason())) {
    return true;
  }
  ComPtr<IDXGIFactory4> factory;
  LUID luid{};
  return SharedResourceAdapter(cef_shared_handle, &factory, &luid) &&
         (luid.LowPart != g_d3d11->luid.LowPart ||
          luid.HighPart != g_d3d11->luid.HighPart);
}

void ResetContext(std::vector<uint64_t>* retired) {
  const std::vector<uint64_t> slots =
      g_surfaces.RetireAll([](SurfaceSlots&) {});
  retired->insert(retired->end(), slots.begin(), slots.end());
  g_direct_swapchains.clear();
  g_d3d11.reset();
}

// The returned texture stays cached while CEF keeps it in its pool, but its
// pixels are only Chromium's frame until this paint callback returns.
ID3D11Texture2D* OpenCefTexture(const AcceleratedSurfaceKey& surface,
                                HANDLE cef_shared_handle,
                                std::vector<uint64_t>* retired) {
  if (g_d3d11) {
    SourceCache& sources = g_surfaces[surface].extra;
    if (ID3D11Texture2D* cached = sources.Find(cef_shared_handle)) {
      return cached;
    }
    ComPtr<ID3D11Texture2D> texture;
    const HRESULT hr = g_d3d11->device->OpenSharedResource1(
        cef_shared_handle, IID_PPV_ARGS(&texture));
    if (SUCCEEDED(hr)) {
      return sources.Insert(cef_shared_handle, std::move(texture));
    }
    if (!ContextIsStale(cef_shared_handle)) {
      LogFailure("OpenSharedResource1 failed", hr);
      return nullptr;
    }
    std::fprintf(stderr,
                 "Sabine CEF: the graphics device was reset; recreating the "
                 "copy device\n");
    ResetContext(retired);
  }
  g_d3d11 = CreateContext(cef_shared_handle);
  if (!g_d3d11) {
    return nullptr;
  }
  ComPtr<ID3D11Texture2D> texture;
  const HRESULT hr = g_d3d11->device->OpenSharedResource1(
      cef_shared_handle, IID_PPV_ARGS(&texture));
  if (FAILED(hr)) {
    LogFailure("OpenSharedResource1 failed", hr);
    return nullptr;
  }
  return g_surfaces[surface].extra.Insert(cef_shared_handle,
                                          std::move(texture));
}

bool SupportedFormat(DXGI_FORMAT format) {
  return format == DXGI_FORMAT_B8G8R8A8_UNORM ||
         format == DXGI_FORMAT_R8G8B8A8_UNORM;
}

bool DeviceWasLost(HRESULT hr) {
  return hr == DXGI_ERROR_DEVICE_REMOVED || hr == DXGI_ERROR_DEVICE_RESET ||
         (g_d3d11 && FAILED(g_d3d11->device->GetDeviceRemovedReason()));
}

DirectPresentStatus EnsureDirectSwapchain(DirectSwapchain* direct,
                                          UINT width,
                                          UINT height,
                                          DXGI_FORMAT format,
                                          bool transparent,
                                          bool* lost) {
  if (direct->swapchain && direct->transparent != transparent) {
    direct->Reset();
  }
  if (direct->swapchain &&
      (direct->width != width || direct->height != height ||
       direct->format != format)) {
    const HRESULT hr =
        direct->swapchain->ResizeBuffers(2, width, height, format, 0);
    if (SUCCEEDED(hr)) {
      direct->width = width;
      direct->height = height;
      direct->format = format;
      return DirectPresentStatus::kPresented;
    }
    if (DeviceWasLost(hr)) {
      *lost = true;
      return DirectPresentStatus::kDropped;
    }
    LogFailure("direct swapchain resize failed", hr);
    direct->Reset();
  }
  if (direct->swapchain) {
    return DirectPresentStatus::kPresented;
  }

  ComPtr<IDXGIFactoryMedia> factory_media;
  HRESULT hr = g_d3d11->factory.As(&factory_media);
  if (FAILED(hr)) {
    LogFailure("IDXGIFactoryMedia is unavailable for direct presentation", hr);
    return DirectPresentStatus::kUnsupported;
  }

  HANDLE surface_handle = nullptr;
  hr = DCompositionCreateSurfaceHandle(COMPOSITIONOBJECT_ALL_ACCESS, nullptr,
                                       &surface_handle);
  if (FAILED(hr) || !surface_handle) {
    LogFailure("DCompositionCreateSurfaceHandle failed", hr);
    return DirectPresentStatus::kUnsupported;
  }

  DXGI_SWAP_CHAIN_DESC1 desc{};
  desc.Width = width;
  desc.Height = height;
  desc.Format = format;
  desc.Stereo = FALSE;
  desc.SampleDesc.Count = 1;
  desc.SampleDesc.Quality = 0;
  desc.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
  desc.BufferCount = 2;
  desc.Scaling = DXGI_SCALING_STRETCH;
  desc.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
  desc.AlphaMode =
      transparent ? DXGI_ALPHA_MODE_PREMULTIPLIED : DXGI_ALPHA_MODE_IGNORE;
  desc.Flags = 0;

  ComPtr<IDXGISwapChain1> swapchain;
  hr = factory_media->CreateSwapChainForCompositionSurfaceHandle(
      g_d3d11->device.Get(), surface_handle, &desc, nullptr, &swapchain);
  if (FAILED(hr)) {
    CloseHandle(surface_handle);
    if (DeviceWasLost(hr)) {
      *lost = true;
      return DirectPresentStatus::kDropped;
    }
    LogFailure("CreateSwapChainForCompositionSurfaceHandle failed", hr);
    return DirectPresentStatus::kUnsupported;
  }

  direct->swapchain = std::move(swapchain);
  direct->surface_handle = surface_handle;
  direct->surface_id = ++g_next_direct_surface_id;
  direct->width = width;
  direct->height = height;
  direct->format = format;
  direct->transparent = transparent;
  return DirectPresentStatus::kPresented;
}

}  // namespace

bool CopyAcceleratedD3d11Frame(const AcceleratedSurfaceKey& surface,
                               HANDLE cef_shared_handle,
                               const DamageRegion& damage,
                               AccelD3d11CopiedFrame* out) {
  if (!cef_shared_handle) {
    return false;
  }
  ID3D11Texture2D* source =
      OpenCefTexture(surface, cef_shared_handle, &out->retired_resource_ids);
  SurfaceSlots& slots = g_surfaces[surface];
  slots.Damage(damage);
  if (!source) {
    return false;
  }
  D3D11_TEXTURE2D_DESC source_desc{};
  source->GetDesc(&source_desc);
  if (source_desc.Width == 0 || source_desc.Height == 0 ||
      !SupportedFormat(source_desc.Format)) {
    return false;
  }
  slots.extra.ForgetOtherSizes(source_desc.Width, source_desc.Height);
  const std::optional<uint32_t> slot_index = slots.FreeSlot();
  if (!slot_index) {
    return false;
  }
  bool lost = false;
  if (!CopyIntoSlot(source, source_desc, &slots.slots[*slot_index], out,
                    &lost)) {
    if (lost) {
      std::fprintf(stderr,
                   "Sabine CEF: a frame copy never finished; recreating the "
                   "copy device\n");
      ResetContext(&out->retired_resource_ids);
    }
    return false;
  }
  slots.Hand(*slot_index, {}, out);
  return true;
}

DirectPresentStatus PresentDirectD3d11Frame(int browser_id,
                                            HANDLE cef_shared_handle,
                                            int visible_x,
                                            int visible_y,
                                            uint32_t visible_width,
                                            uint32_t visible_height,
                                            bool transparent,
                                            DirectD3d11Frame* out) {
  if (!cef_shared_handle || visible_x < 0 || visible_y < 0 ||
      visible_width == 0 || visible_height == 0) {
    return DirectPresentStatus::kDropped;
  }
  const AcceleratedSurfaceKey surface{browser_id, false};
  ID3D11Texture2D* source =
      OpenCefTexture(surface, cef_shared_handle, &out->retired_resource_ids);
  if (!source) {
    return DirectPresentStatus::kDropped;
  }
  D3D11_TEXTURE2D_DESC source_desc{};
  source->GetDesc(&source_desc);
  if (source_desc.Width == 0 || source_desc.Height == 0 ||
      !SupportedFormat(source_desc.Format) ||
      static_cast<uint64_t>(visible_x) + visible_width > source_desc.Width ||
      static_cast<uint64_t>(visible_y) + visible_height > source_desc.Height) {
    return DirectPresentStatus::kDropped;
  }
  g_surfaces[surface].extra.ForgetOtherSizes(source_desc.Width,
                                             source_desc.Height);

  DirectSwapchain& direct = g_direct_swapchains[browser_id];
  bool lost = false;
  const DirectPresentStatus ready =
      EnsureDirectSwapchain(&direct, visible_width, visible_height,
                            source_desc.Format, transparent, &lost);
  if (ready != DirectPresentStatus::kPresented) {
    if (lost) {
      std::fprintf(stderr,
                   "Sabine CEF: the graphics device was reset during direct "
                   "presentation; recreating the copy device\n");
      ResetContext(&out->retired_resource_ids);
    }
    return ready;
  }

  ComPtr<ID3D11Texture2D> backbuffer;
  HRESULT hr = direct.swapchain->GetBuffer(0, IID_PPV_ARGS(&backbuffer));
  if (FAILED(hr)) {
    if (DeviceWasLost(hr)) {
      ResetContext(&out->retired_resource_ids);
      return DirectPresentStatus::kDropped;
    }
    LogFailure("direct swapchain GetBuffer failed", hr);
    direct.Reset();
    return DirectPresentStatus::kUnsupported;
  }

  const D3D11_BOX box{
      static_cast<UINT>(visible_x),
      static_cast<UINT>(visible_y),
      0,
      static_cast<UINT>(visible_x) + visible_width,
      static_cast<UINT>(visible_y) + visible_height,
      1,
  };
  g_d3d11->context->CopySubresourceRegion(backbuffer.Get(), 0, 0, 0, 0, source,
                                          0, &box);
  backbuffer.Reset();

  // CEF recycles `source` as soon as `OnAcceleratedPaint` returns, so the copy
  // must finish reading it before we return or flip.
  const uint64_t value = ++g_d3d11->fence_value;
  if (FAILED(g_d3d11->context->Signal(g_d3d11->fence.Get(), value))) {
    ResetContext(&out->retired_resource_ids);
    return DirectPresentStatus::kDropped;
  }
  g_d3d11->context->Flush();
  if (!WaitForFence(value)) {
    std::fprintf(stderr,
                 "Sabine CEF: a direct frame copy never finished; recreating "
                 "the copy device\n");
    ResetContext(&out->retired_resource_ids);
    return DirectPresentStatus::kDropped;
  }

  hr = direct.swapchain->Present(0, 0);
  if (FAILED(hr)) {
    if (DeviceWasLost(hr)) {
      ResetContext(&out->retired_resource_ids);
      return DirectPresentStatus::kDropped;
    }
    LogFailure("direct swapchain Present failed", hr);
    direct.Reset();
    return DirectPresentStatus::kUnsupported;
  }

  out->surface_id = direct.surface_id;
  out->surface_handle = direct.surface_handle;
  return DirectPresentStatus::kPresented;
}

std::vector<uint64_t> RetireAcceleratedD3d11Browser(int browser_id) {
  g_direct_swapchains.erase(browser_id);
  return g_surfaces.RetireBrowser(browser_id, [](SurfaceSlots&) {});
}

void ReleaseAcceleratedD3d11Frame(uint64_t slot_token) {
  g_surfaces.Release(slot_token);
}

}  // namespace sabine_osr
