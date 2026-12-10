// ☢️ WARNING: RADIOACTIVE WINDOWS SLOP BELOW ☢️
//
// Every DirectComposition surface handle a surface announces must already be
// duplicated into the window host process, and closed there again if the
// message carrying it never reaches the host.

#include <windows.h>

#include "common/trace.h"
#include "osr/accelerated/paint.h"
#include "osr/accelerated/protocol.h"
#include "osr/accelerated/windows/d3d11_copy.h"

namespace sabine_osr {

namespace {

uint32_t DirectKindFor(uint32_t accel_kind) {
  switch (accel_kind) {
    case kPopupAccel:
      return kPopupDirect;
    case kGuestAccel:
      return kGuestDirect;
    default:
      return kMainDirect;
  }
}

}  // namespace

void AcceleratedPaint::NotifyDirectOnNextFrame() {
  for (auto& [key, state] : direct_surfaces_) {
    state.notify_needed = true;
  }
}

void AcceleratedPaint::RebindDirect() {
  direct_surfaces_.clear();
}

AcceleratedPaint::Presented AcceleratedPaint::PresentDirect(
    CefRefPtr<CefBrowser> browser,
    cef_paint_element_type_t type,
    const CefAcceleratedPaintInfo& info,
    const AcceleratedTarget& target,
    const CefRect& visible,
    bool transparent) {
  const AcceleratedSurfaceKey surface{browser->GetIdentifier(),
                                      type == PET_POPUP};
  // Popups and guests always carry alpha for rounded corners, shadows, and
  // transparent regions; only the main page follows the window's opacity.
  const bool surface_transparent = target.kind != kMainAccel || transparent;

  DirectD3d11Frame frame{};
  const DirectPresentStatus status = PresentDirectD3d11Frame(
      surface, info.shared_texture_handle, visible.x, visible.y,
      static_cast<uint32_t>(visible.width),
      static_cast<uint32_t>(visible.height), surface_transparent, &frame);
  if (status == DirectPresentStatus::kDropped) {
    dropped_.Add(surface);
    return Presented::kDropped;
  }
  if (status == DirectPresentStatus::kUnsupported) {
    ReportUnavailable({AcceleratedDropKind::kHandOver});
    return Presented::kDropped;
  }

  DirectSurfaceState& state = direct_surfaces_[surface];
  const bool need_announce = frame.surface_id != state.announced_surface_id;
  const bool resize_in_flight =
      target.kind == kMainAccel && transport_.ResizeInFlight();
  const bool need_notify =
      need_announce || state.notify_needed || resize_in_flight ||
      visible.width != state.width || visible.height != state.height ||
      target.x != state.x || target.y != state.y || TraceEnabled();
  if (!need_notify) {
    return Presented::kSent;
  }

  uint64_t remote_handle = 0;
  if (need_announce) {
    remote_handle = transport_.parent_process().Duplicate(frame.surface_handle);
    if (remote_handle == 0) {
      ReportUnavailable({AcceleratedDropKind::kHandOver});
      return Presented::kDropped;
    }
  }

  const std::vector<char> payload =
      BuildDirectPayload(target.guest_id, remote_handle);
  const bool sent = transport_.Send(
      DirectKindFor(target.kind), static_cast<uint32_t>(visible.width),
      static_cast<uint32_t>(visible.height), target.x, target.y, payload.data(),
      static_cast<uint32_t>(payload.size()));
  if (!sent) {
    if (remote_handle != 0) {
      transport_.parent_process().Close(remote_handle);
    }
    return Presented::kUnsent;
  }

  if (need_announce) {
    state.announced_surface_id = frame.surface_id;
  }
  state.width = visible.width;
  state.height = visible.height;
  state.x = target.x;
  state.y = target.y;
  state.notify_needed = false;
  return Presented::kSent;
}

void AcceleratedPaint::ReleaseSlot(uint64_t /*slot_token*/) {}

void AcceleratedPaint::RetireSurfaces(int browser_id) {
  direct_surfaces_.erase({browser_id, false});
  direct_surfaces_.erase({browser_id, true});
  RetireDirectD3d11Browser(browser_id);
}

void AcceleratedPaint::SendRetire(const std::vector<uint64_t>& /*ids*/) {}

}  // namespace sabine_osr
