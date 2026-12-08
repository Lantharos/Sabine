#ifndef SABINE_CEF_HOST_OSR_ACCELERATED_LINUX_DMABUF_COPY_H_
#define SABINE_CEF_HOST_OSR_ACCELERATED_LINUX_DMABUF_COPY_H_

#include <cstdint>
#include <vector>

#include "include/internal/cef_types_wrappers.h"
#include "osr/accelerated/slot_ring.h"

namespace sabine_osr {

struct AccelDmabufCopiedFrame : CopiedSlot {
  // Owned by the slot; valid until the resource is retired.
  int fd = -1;
  uint64_t modifier = 0;
  uint32_t stride = 0;
  uint32_t offset = 0;
  // The copy device was lost and replaced, and with it every slot of every
  // surface, so every surface needs a new frame.
  bool device_reopened = false;
};

// kReopening means the copy device was lost and no new one could be opened
// yet; the frame is dropped and should be painted again shortly.
enum class DmabufCopy { kCopied, kSlotsBusy, kReopening, kFailed };

bool AcceleratedDmabufAvailable();

// CEF returns its dma-bufs to Chromium's pool when OnAcceleratedPaint returns,
// so each frame is copied on the GPU into a Sabine-owned dma-buf that stays
// valid until the compositor releases its slot. Only the pixels that changed
// since the chosen slot last received a frame are copied, together with the
// pixels its previous copy took from a frame that may still have been drawing.
DmabufCopy CopyAcceleratedDmabufFrame(const AcceleratedSurfaceKey& surface,
                                      const CefAcceleratedPaintInfo& info,
                                      const DamageRegion& damage,
                                      AccelDmabufCopiedFrame* out);
// Copies the last frame a surface received again, from the dma-buf it still
// holds. Once the page has stopped painting, Chromium has finished drawing
// that frame, so the copy holds every pixel as drawn, also those Chromium
// changed without reporting them as damage. Only the pixels around what the
// page painted since its last settled frame are copied, unless frames may
// have been copied half drawn, which makes the whole frame copied again.
DmabufCopy CopyFinishedDmabufFrame(const AcceleratedSurfaceKey& surface,
                                   AccelDmabufCopiedFrame* out);
void ReleaseAcceleratedDmabufFrame(uint64_t slot_token);
std::vector<uint64_t> RetireAcceleratedDmabufBrowser(int browser_id);

}  // namespace sabine_osr

#endif
