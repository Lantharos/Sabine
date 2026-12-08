#ifndef SABINE_CEF_HOST_OSR_ACCELERATED_DAMAGE_H_
#define SABINE_CEF_HOST_OSR_ACCELERATED_DAMAGE_H_

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <optional>
#include <tuple>

namespace sabine_osr {

// The browser surface a run of accelerated frames belongs to.
struct AcceleratedSurfaceKey {
  int browser_id = 0;
  bool popup = false;

  bool operator<(const AcceleratedSurfaceKey& other) const {
    return std::tie(browser_id, popup) <
           std::tie(other.browser_id, other.popup);
  }
};

// A rectangle of texture pixels.
struct PixelRegion {
  int x = 0;
  int y = 0;
  int width = 0;
  int height = 0;

  static PixelRegion Whole(int width, int height) {
    return PixelRegion{0, 0, width, height};
  }

  bool empty() const { return width <= 0 || height <= 0; }
  int64_t area() const {
    return empty() ? 0 : static_cast<int64_t>(width) * height;
  }

  bool Intersects(const PixelRegion& other) const {
    return !empty() && !other.empty() && x < other.x + other.width &&
           other.x < x + width && y < other.y + other.height &&
           other.y < y + height;
  }

  void Unite(const PixelRegion& other) {
    if (other.empty()) {
      return;
    }
    if (empty()) {
      *this = other;
      return;
    }
    const int right = std::max(x + width, other.x + other.width);
    const int bottom = std::max(y + height, other.y + other.height);
    x = std::min(x, other.x);
    y = std::min(y, other.y);
    width = right - x;
    height = bottom - y;
  }

  PixelRegion Grown(int margin) const {
    return PixelRegion{x - margin, y - margin, width + 2 * margin,
                       height + 2 * margin};
  }

  PixelRegion Within(int surface_width, int surface_height) const {
    const int left = std::clamp(x, 0, surface_width);
    const int top = std::clamp(y, 0, surface_height);
    const int right = std::clamp(x + width, left, surface_width);
    const int bottom = std::clamp(y + height, top, surface_height);
    return PixelRegion{left, top, right - left, bottom - top};
  }
};

// Texture pixels that changed, as a few disjoint rectangles, so a caret in
// one corner and a clock in the other are copied as two small rectangles
// instead of their bounding box. Rectangles that overlap, or whose bounding
// box is barely larger than they are, become one, and so do the closest
// ones once there would be more than `kDamageRects`.
class DamageRegion {
 public:
  static constexpr size_t kDamageRects = 4;

  DamageRegion() = default;
  explicit DamageRegion(const PixelRegion& rect) { Unite(rect); }

  static DamageRegion Whole(int width, int height) {
    return DamageRegion(PixelRegion::Whole(width, height));
  }

  bool empty() const { return count_ == 0; }
  const PixelRegion* begin() const { return rects_.data(); }
  const PixelRegion* end() const { return rects_.data() + count_; }

  PixelRegion Bounds() const {
    PixelRegion bounds;
    for (const PixelRegion& rect : *this) {
      bounds.Unite(rect);
    }
    return bounds;
  }

  void Unite(const DamageRegion& other) {
    for (const PixelRegion& rect : other) {
      Unite(rect);
    }
  }

  void Unite(PixelRegion rect) {
    if (rect.empty()) {
      return;
    }
    while (true) {
      const std::optional<size_t> partner = MergePartner(rect);
      if (!partner) {
        break;
      }
      rect.Unite(rects_[*partner]);
      Remove(*partner);
    }
    rects_[count_++] = rect;
  }

  DamageRegion Grown(int margin) const {
    DamageRegion grown;
    for (const PixelRegion& rect : *this) {
      grown.Unite(rect.Grown(margin));
    }
    return grown;
  }

  DamageRegion Within(int surface_width, int surface_height) const {
    DamageRegion within;
    for (const PixelRegion& rect : *this) {
      within.Unite(rect.Within(surface_width, surface_height));
    }
    return within;
  }

 private:
  // The rectangle `rect` has to become one with: one it overlaps or that
  // shares most of its bounding box, else the one whose bounding box wastes
  // the fewest pixels once there is no room left.
  std::optional<size_t> MergePartner(const PixelRegion& rect) const {
    std::optional<size_t> closest;
    int64_t closest_waste = 0;
    for (size_t index = 0; index < count_; ++index) {
      const PixelRegion& existing = rects_[index];
      PixelRegion bounds = existing;
      bounds.Unite(rect);
      const int64_t covered = existing.area() + rect.area();
      const int64_t waste = bounds.area() - covered;
      if (existing.Intersects(rect) || waste * 4 <= covered) {
        return index;
      }
      if (!closest || waste < closest_waste) {
        closest = index;
        closest_waste = waste;
      }
    }
    return count_ == kDamageRects ? closest : std::nullopt;
  }

  void Remove(size_t index) { rects_[index] = rects_[--count_]; }

  std::array<PixelRegion, kDamageRects> rects_{};
  size_t count_ = 0;
};

}  // namespace sabine_osr

#endif
