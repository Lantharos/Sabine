#ifndef SABINE_CEF_HOST_OSR_GUEST_REGISTRY_H_
#define SABINE_CEF_HOST_OSR_GUEST_REGISTRY_H_

#include <map>
#include <string>
#include <vector>

#include "include/cef_browser.h"
#include "include/cef_values.h"
#include "osr/guest/request.h"
#include "osr/input/intercept.h"

// Guest id reserved for the `sabine.popup` surface.
extern const char kSabinePopupGuestId[];
// Guest id of the DevTools docked in development windows, which pages neither
// see nor manage.
extern const char kSabineDevToolsGuestId[];

// Whether |id| names one of Sabine's own surfaces, which pages neither see
// nor manage through `sabine.guest`.
bool IsInternalGuestId(const std::string& id);

struct GuestPoint {
  double x;
  double y;
};

struct GuestView {
  std::string id;
  CefRefPtr<CefBrowser> browser;
  // In the page's CSS pixels, from the window's content area.
  CefRect bounds;
  // The zoom of the window's page, which the guest moves, grows and zooms
  // with. Sabine's DevTools sits beside the page and stays at 1.
  double page_zoom = 1.0;
  std::string url;
  std::string title;
  std::string partition;
  bool visible = true;
  bool allow_bridge = false;
  CefRefPtr<CefDictionaryValue> bridge_policy;
  bool allow_downloads = true;
  // The permissions the guest may ask the person for, of those the app
  // declares.
  std::vector<std::string> permissions;
  std::vector<InterceptedShortcut> intercepted_shortcuts;
  bool intercept_horizontal_wheel = false;
  bool painted = false;
  bool loading = false;
  GuestPopupPolicy popup_policy = GuestPopupPolicy::kDeny;
  bool opened_by_popup = false;
  double zoom = 1.0;

  bool ShownToPage() const { return !IsInternalGuestId(id); }
  bool FollowsPageZoom() const { return id != kSabineDevToolsGuestId; }
  // Where the guest sits in the window's view.
  CefRect ViewBounds() const;
  // A rect of the guest's own coordinates, placed in the window's view.
  CefRect ToView(const CefRect& rect) const;
  // A point of the window's view in the guest's own coordinates.
  GuestPoint FromView(double x, double y) const;
};

/// Guest views keyed by id, with a separate bottom-to-top z-order used for
/// pointer hit testing and paint ordering.
class GuestRegistry {
 public:
  GuestView* Find(const std::string& id);
  const GuestView* Find(const std::string& id) const;
  GuestView* FindByBrowser(const CefRefPtr<CefBrowser>& browser);
  GuestView* Insert(GuestView guest);
  void Erase(const std::string& id);
  void Raise(const std::string& id);
  GuestView* TopmostAt(double x, double y);
  std::vector<GuestView*> InZOrder();
  std::vector<const GuestView*> InZOrder() const;
  void SetCovered(bool covered) { covered_ = covered; }
  bool Covered() const { return covered_; }

 private:
  std::map<std::string, GuestView> guests_;
  std::vector<std::string> z_order_;
  bool covered_ = false;
};

#endif
