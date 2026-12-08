#include <algorithm>
#include <cstdint>
#include <iostream>
#include <string>
#include <vector>

#include "osr/accelerated/damage.h"

namespace {

using sabine_osr::DamageRegion;
using sabine_osr::PixelRegion;

int failures = 0;

void Expect(bool condition, const std::string& description) {
  if (!condition) {
    std::cerr << "failed: " << description << std::endl;
    ++failures;
  }
}

bool Covers(const DamageRegion& region, const PixelRegion& pixels) {
  int64_t covered = 0;
  for (const PixelRegion& rect : region) {
    const int left = std::max(rect.x, pixels.x);
    const int top = std::max(rect.y, pixels.y);
    const int right = std::min(rect.x + rect.width, pixels.x + pixels.width);
    const int bottom = std::min(rect.y + rect.height, pixels.y + pixels.height);
    covered += PixelRegion{left, top, right - left, bottom - top}.area();
  }
  return covered == pixels.area();
}

bool Disjoint(const DamageRegion& region) {
  const std::vector<PixelRegion> rects(region.begin(), region.end());
  for (size_t a = 0; a < rects.size(); ++a) {
    for (size_t b = a + 1; b < rects.size(); ++b) {
      if (rects[a].Intersects(rects[b])) {
        return false;
      }
    }
  }
  return true;
}

size_t Count(const DamageRegion& region) {
  return static_cast<size_t>(region.end() - region.begin());
}

}  // namespace

int main() {
  DamageRegion corners;
  corners.Unite(PixelRegion{10, 10, 2, 20});
  corners.Unite(PixelRegion{1800, 1000, 100, 30});
  Expect(Count(corners) == 2, "distant rectangles stay apart");

  DamageRegion lines;
  lines.Unite(PixelRegion{100, 100, 400, 20});
  lines.Unite(PixelRegion{100, 120, 380, 20});
  Expect(Count(lines) == 1, "adjacent lines become one rectangle");

  DamageRegion scattered;
  std::vector<PixelRegion> inputs;
  for (int index = 0; index < 40; ++index) {
    const PixelRegion rect{(index * 397) % 1900, (index * 211) % 1060,
                           5 + index % 30, 7 + index % 13};
    inputs.push_back(rect);
    scattered.Unite(rect);
  }
  Expect(Count(scattered) <= DamageRegion::kDamageRects,
         "no more rectangles than a copy takes");
  Expect(Disjoint(scattered), "rectangles never overlap");
  for (const PixelRegion& rect : inputs) {
    Expect(Covers(scattered, rect), "every damaged pixel stays covered");
  }

  const PixelRegion surface = PixelRegion::Whole(1900, 1020);
  const DamageRegion grown = corners.Grown(32).Within(1900, 1020);
  Expect(Disjoint(grown), "grown rectangles never overlap");
  Expect(Covers(grown, PixelRegion{0, 0, 44, 62}) &&
             Covers(grown, PixelRegion{1768, 968, 132, 52}),
         "a grown region covers the margin within the surface");
  Expect(Covers(DamageRegion(surface), grown.Bounds()),
         "a grown region stays within the surface");

  return failures == 0 ? 0 : 1;
}
