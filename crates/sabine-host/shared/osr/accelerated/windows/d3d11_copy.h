#ifndef SABINE_CEF_HOST_OSR_ACCELERATED_WINDOWS_D3D11_COPY_H_
#define SABINE_CEF_HOST_OSR_ACCELERATED_WINDOWS_D3D11_COPY_H_

#include <windows.h>

#include <cstdint>

#include "osr/accelerated/slot_ring.h"

namespace sabine_osr {

enum class DirectPresentStatus {
  kPresented,
  kDropped,
  kUnsupported,
};

struct DirectD3d11Frame {
  uint64_t surface_id = 0;
  HANDLE surface_handle = nullptr;
};

/// Copy CEF's pooled shared texture directly into a browser-owned
/// DirectComposition swapchain and flip it. Works for main, popup, and guest
/// surfaces alike. CEF recycles the source handle when `OnAcceleratedPaint`
/// returns, so the copy finishes on a D3D11 fence before returning.
DirectPresentStatus PresentDirectD3d11Frame(
    const AcceleratedSurfaceKey& surface,
    HANDLE cef_shared_handle,
    int visible_x,
    int visible_y,
    uint32_t visible_width,
    uint32_t visible_height,
    bool transparent,
    DirectD3d11Frame* out);

void RetireDirectD3d11Browser(int browser_id);

}  // namespace sabine_osr

#endif
