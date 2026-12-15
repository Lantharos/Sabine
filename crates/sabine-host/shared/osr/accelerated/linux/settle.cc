#include <algorithm>

#include "include/base/cef_callback.h"
#include "include/wrapper/cef_closure_task.h"
#include "osr/accelerated/linux/copy_sync.h"
#include "osr/handler.h"

// Chromium changes some pixels without reporting them as damage, such as the
// edges of icons and rounded corners when an animated layer comes or goes.
// Once a page stops painting, Chromium paints it once more, and that frame is
// copied around what the page painted since it last paused, with a margin, so
// the window settles on the page as drawn.
//
// Before Chromium 158 it also hands over frames it is still drawing, and
// drivers that attach no implicit fence to the dma-buf, such as NVIDIA's, let
// such a frame be copied half drawn (chromiumembedded/cef#4313). A frame
// painted on request could be half drawn too, so there the whole last frame
// is copied again from the dma-buf Chromium drew it into.

namespace sabine_osr {

namespace {

constexpr std::chrono::milliseconds kSettleDelay{100};
constexpr int kSettleMargin = 32;

}  // namespace

void AcceleratedPaint::SettleWhenPaused(const AcceleratedSurfaceKey& surface,
                                        CefRefPtr<CefBrowser> browser,
                                        const Content& content,
                                        const DamageRegion& damage) {
  UnsettledFrame& frame = unsettled_frames_[surface];
  frame.browser = browser;
  frame.content = content;
  frame.painted_at = std::chrono::steady_clock::now();
  frame.painted.Unite(damage);
  if (!settle_pending_) {
    ScheduleSettle(kSettleDelay);
  }
}

void AcceleratedPaint::ScheduleSettle(std::chrono::milliseconds delay) {
  settle_pending_ = true;
  CefPostDelayedTask(TID_UI,
                     CefCreateClosureTask(base::BindOnce(
                         [](CefRefPtr<SabineOsrHandler> owner) {
                           owner->accelerated_.SettlePausedFrames();
                         },
                         CefRefPtr<SabineOsrHandler>(owner_))),
                     delay.count());
}

void AcceleratedPaint::SettlePausedFrames() {
  settle_pending_ = false;
  const auto now = std::chrono::steady_clock::now();
  auto next = kSettleDelay;
  for (auto it = unsettled_frames_.begin(); it != unsettled_frames_.end();) {
    const auto paused = now - it->second.painted_at;
    if (paused < kSettleDelay) {
      next = std::min(next, std::chrono::ceil<std::chrono::milliseconds>(
                                kSettleDelay - paused));
      ++it;
      continue;
    }
    if (!SettleFrame(it->first, it->second)) {
      next = std::min(next, std::chrono::milliseconds{16});
      ++it;
      continue;
    }
    it = unsettled_frames_.erase(it);
  }
  if (!unsettled_frames_.empty()) {
    ScheduleSettle(next);
  }
}

bool AcceleratedPaint::SettleFrame(const AcceleratedSurfaceKey& surface,
                                   const UnsettledFrame& frame) {
  if (failed_) {
    return true;
  }
  if (GuestView* guest = owner_->guests_.ForBrowser(frame.browser)) {
    if (!guest->visible) {
      return true;
    }
  } else if (!owner_->FitsView(frame.content.visible.width,
                               frame.content.visible.height)) {
    return true;
  }
  if (!FramesMayStillBeDrawing()) {
    settling_frames_[surface] = frame.painted.Grown(kSettleMargin);
    frame.browser->GetHost()->Invalidate(PET_VIEW);
    return true;
  }
  const std::optional<AcceleratedTarget> target =
      owner_->AcceleratedTargetFor(frame.browser, PET_VIEW);
  if (!target) {
    return true;
  }
  AccelDmabufCopiedFrame copied_dmabuf{};
  const DmabufCopy result = CopyFinishedDmabufFrame(surface, &copied_dmabuf);
  if (result == DmabufCopy::kSlotsBusy) {
    return false;
  }
  if (result == DmabufCopy::kReopening) {
    RepaintAllSoon();
  }
  CopiedFrame copied{};
  if (ShareDmabufCopy(result, copied_dmabuf, &copied)) {
    Send(*target, copied, frame.content);
  }
  return true;
}

bool AcceleratedPaint::TakeSettleDamage(const AcceleratedSurfaceKey& surface,
                                        int width,
                                        int height,
                                        DamageRegion* damage) {
  const auto settling = settling_frames_.find(surface);
  if (settling == settling_frames_.end()) {
    return false;
  }
  damage->Unite(settling->second.Within(width, height));
  settling_frames_.erase(settling);
  return true;
}

}  // namespace sabine_osr
