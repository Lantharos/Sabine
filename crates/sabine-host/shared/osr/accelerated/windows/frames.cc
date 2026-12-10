// ☢️ WARNING: RADIOACTIVE WINDOWS SLOP BELOW ☢️
//
// Every handle a frame names must already be open in the window host that
// owns the browser, so each texture is duplicated into that process once, and
// closed there again when the frame carrying it never reaches it.

#include <windows.h>

#include "common/trace.h"
#include "osr/accelerated/protocol.h"
#include "osr/accelerated/share.h"
#include "osr/accelerated/windows/d3d11_copy.h"

namespace sabine_osr {

void AcceleratedPaint::SetDirectPresent(bool enabled, bool rebind) {
  if (!enabled) {
    if (direct_present_) {
      direct_present_ = false;
      direct_resumed_accel_ = true;
    }
    return;
  }
  if (direct_failed_) {
    const std::vector<char> payload = BuildMainDirectPayload(0);
    transport_.Send(kMainDirect, 0, 0, 0, 0, payload.data(),
                    static_cast<uint32_t>(payload.size()));
    return;
  }
  direct_present_ = true;
  direct_notify_needed_ = true;
  if (rebind) {
    announced_direct_surface_id_ = 0;
  }
}

AcceleratedPaint::DirectPresented AcceleratedPaint::PresentDirect(
    CefRefPtr<CefBrowser> browser,
    const CefAcceleratedPaintInfo& info,
    const CefRect& visible,
    bool transparent) {
  const int browser_id = browser->GetIdentifier();
  const AcceleratedSurfaceKey surface{browser_id, false};
  copied_captures_.erase(surface);

  DirectD3d11Frame frame{};
  const DirectPresentStatus status = PresentDirectD3d11Frame(
      browser_id, info.shared_texture_handle, visible.x, visible.y,
      static_cast<uint32_t>(visible.width),
      static_cast<uint32_t>(visible.height), transparent, &frame);
  RetireEverywhere(frame.retired_resource_ids);
  if (status == DirectPresentStatus::kDropped) {
    dropped_.Add(surface);
    return DirectPresented::kDropped;
  }
  if (status == DirectPresentStatus::kUnsupported) {
    direct_failed_ = true;
    direct_present_ = false;
    direct_resumed_accel_ = true;
    const std::vector<char> payload = BuildMainDirectPayload(0);
    transport_.Send(kMainDirect, 0, 0, 0, 0, payload.data(),
                    static_cast<uint32_t>(payload.size()));
    return DirectPresented::kFallback;
  }

  const bool need_announce = frame.surface_id != announced_direct_surface_id_;
  const bool need_notify =
      need_announce || direct_notify_needed_ || transport_.ResizeInFlight() ||
      visible.width != last_direct_width_ ||
      visible.height != last_direct_height_ || TraceEnabled();
  if (need_notify) {
    uint64_t remote_handle = 0;
    if (need_announce) {
      remote_handle =
          transport_.parent_process().Duplicate(frame.surface_handle);
      if (remote_handle == 0) {
        direct_failed_ = true;
        direct_present_ = false;
        direct_resumed_accel_ = true;
        const std::vector<char> payload = BuildMainDirectPayload(0);
        transport_.Send(kMainDirect, 0, 0, 0, 0, payload.data(),
                        static_cast<uint32_t>(payload.size()));
        return DirectPresented::kFallback;
      }
    }
    const std::vector<char> payload = BuildMainDirectPayload(remote_handle);
    const bool sent =
        transport_.Send(kMainDirect, static_cast<uint32_t>(visible.width),
                        static_cast<uint32_t>(visible.height), 0, 0,
                        payload.data(), static_cast<uint32_t>(payload.size()));
    if (!sent) {
      if (remote_handle != 0) {
        transport_.parent_process().Close(remote_handle);
      }
      return DirectPresented::kDropped;
    }
    if (need_announce) {
      announced_direct_surface_id_ = frame.surface_id;
    }
    last_direct_width_ = visible.width;
    last_direct_height_ = visible.height;
    direct_notify_needed_ = false;
  }
  return DirectPresented::kPresented;
}

bool AcceleratedPaint::Copy(const AcceleratedSurfaceKey& surface,
                            const DamageRegion& damage,
                            const CefAcceleratedPaintInfo& info,
                            CopiedFrame* out) {
  AccelD3d11CopiedFrame copied{};
  const bool copied_frame = CopyAcceleratedD3d11Frame(
      surface, info.shared_texture_handle, damage, &copied);
  RetireEverywhere(copied.retired_resource_ids);
  if (!copied_frame) {
    return false;
  }
  return ShareCopiedSlot(
      copied,
      [&](uint64_t* shared_handle) {
        *shared_handle =
            transport_.parent_process().Duplicate(copied.shared_handle);
        return *shared_handle != 0;
      },
      out);
}

void AcceleratedPaint::Discard(const CopiedFrame& frame) {
  if (frame.shared_handle != 0) {
    announced_resources_.erase(frame.resource_id);
    transport_.parent_process().Close(frame.shared_handle);
  }
  ReleaseAcceleratedD3d11Frame(frame.slot_token);
}

void AcceleratedPaint::ReleaseSlot(uint64_t slot_token) {
  ReleaseAcceleratedD3d11Frame(slot_token);
}

void AcceleratedPaint::RetireSurfaces(int browser_id) {
  RetireResources(RetireAcceleratedD3d11Browser(browser_id));
}

void AcceleratedPaint::SendRetire(const std::vector<uint64_t>& resource_ids) {
  const std::vector<char> payload = BuildAccelRetirePayload(resource_ids);
  transport_.Send(kAccelRetire, 0, 0, 0, 0, payload.data(),
                  static_cast<uint32_t>(payload.size()));
}

}  // namespace sabine_osr
