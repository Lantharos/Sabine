#include "osr/guest/guests.h"

#include <iostream>
#include <string>
#include <utility>
#include <vector>

#include "common/bridge_policy.h"
#include "common/json.h"
#include "include/base/cef_callback.h"
#include "include/cef_devtools_message_observer.h"
#include "include/wrapper/cef_closure_task.h"
#include "include/wrapper/cef_helpers.h"
#include "osr/guest/events.h"
#include "osr/handler.h"

using namespace sabine_osr;

namespace {

int g_next_capture_id = 1 << 29;

class GuestCaptureObserver : public CefDevToolsMessageObserver {
 public:
  GuestCaptureObserver(CefRefPtr<SabineOsrHandler> owner,
                       std::string browser_id,
                       std::string request_id,
                       int message_id)
      : owner_(std::move(owner)),
        browser_id_(std::move(browser_id)),
        request_id_(std::move(request_id)),
        message_id_(message_id) {}

  void Hold(CefRefPtr<CefRegistration> registration) {
    registration_ = std::move(registration);
  }

  void FailNow(const std::string& message) {
    Finish(false, JsonMessage(message));
  }

  void OnDevToolsMethodResult(CefRefPtr<CefBrowser> browser,
                              int message_id,
                              bool success,
                              const void* result,
                              size_t result_size) override {
    if (message_id != message_id_) {
      return;
    }
    const std::string data =
        success && result && result_size > 0
            ? JsonObject::Parse(
                  std::string(static_cast<const char*>(result), result_size))
                  .String("data")
            : std::string();
    if (!data.empty()) {
      Finish(true, "{\"dataUrl\":\"" +
                       JsonEscape("data:image/png;base64," + data) + "\"}");
    } else {
      Finish(false, JsonMessage("guest has no frame to capture"));
    }
  }

  void OnDevToolsAgentDetached(CefRefPtr<CefBrowser> browser) override {
    Finish(false, JsonMessage("guest closed during capture"));
  }

 private:
  void Finish(bool ok, std::string payload) {
    if (finished_) {
      return;
    }
    finished_ = true;
    CefPostTask(TID_UI, base::BindOnce(&GuestCaptureObserver::CompleteOnUi,
                                       CefRefPtr<GuestCaptureObserver>(this),
                                       ok, std::move(payload)));
  }

  void CompleteOnUi(bool ok, std::string payload) {
    CEF_REQUIRE_UI_THREAD();
    registration_ = nullptr;
    owner_->ResolveBridgeResponse(browser_id_, request_id_, ok, payload);
  }

  CefRefPtr<SabineOsrHandler> owner_;
  std::string browser_id_;
  std::string request_id_;
  int message_id_;
  bool finished_ = false;
  CefRefPtr<CefRegistration> registration_;

  IMPLEMENT_REFCOUNTING(GuestCaptureObserver);
};

}  // namespace

bool Guests::RunOperation(const std::string& operation,
                          const JsonObject& payload,
                          std::string* response,
                          std::string* error) {
  CEF_REQUIRE_UI_THREAD();
  *response = "{}";
  if (operation == "list") {
    const GuestRegistry& registry = registry_;
    std::vector<const GuestView*> listed;
    for (const GuestView* guest : registry.InZOrder()) {
      if (guest->ShownToPage()) {
        listed.push_back(guest);
      }
    }
    *response = GuestListJson(listed);
    return true;
  }
  if (operation == "setCovered") {
    const bool covered = payload.Bool("covered", false);
    if (registry_.Covered() == covered) {
      return true;
    }
    registry_.SetCovered(covered);
    pending_cover_ = covered;
    if (covered) {
      Focus(std::string());
    }
    for (GuestView* guest : registry_.InZOrder()) {
      ApplyVisibility(*guest);
    }
    if (covered && owner_->browser_) {
      owner_->browser_->GetHost()->Invalidate(PET_VIEW);
    }
    return true;
  }
  if (operation == "downloadAction") {
    const std::string action = payload.String("action");
    return owner_->downloads_->RunAction(
        payload, action.empty() ? "accept" : action, true, error);
  }

  const std::string id = payload.String("id");
  if (id.empty()) {
    *error = "guest." + operation + " requires an `id`";
    return false;
  }
  GuestView* guest = registry_.Find(id);
  if (guest && !guest->ShownToPage()) {
    *error = "unknown guest id";
    return false;
  }
  if (operation == "destroy") {
    if (!guest && !HasPending(id)) {
      *error = "unknown guest id";
      return false;
    }
    Destroy(id);
    *response = GuestIdJson(id);
    return true;
  }

  if (!guest) {
    *error = "unknown guest id";
    return false;
  }
  CefRefPtr<CefBrowser> browser = guest->browser;
  if (operation == "get") {
    *response = GuestInfoJson(*guest);
    return true;
  }
  if (operation == "setBounds") {
    guest->bounds = ParseGuestBounds(payload, guest->bounds);
    ApplyBounds(*guest);
    *response = GuestInfoJson(*guest);
    return true;
  }
  if (operation == "setVisible") {
    const bool visible = payload.Bool("visible", true);
    if (guest->visible != visible) {
      guest->visible = visible;
      ApplyVisibility(*guest);
    }
    *response = GuestInfoJson(*guest);
    return true;
  }
  if (operation == "focus") {
    Focus(id);
    return true;
  }
  if (!browser) {
    *error = "guest browser is not ready";
    return false;
  }
  if (operation == "navigate") {
    const std::string url = payload.String("url");
    const std::string html = payload.String("html");
    if (url.empty() && html.empty()) {
      *error = "guest.navigate requires a `url` or `html`";
      return false;
    }
    guest->url = url.empty()
                     ? sabine_bridge::TrustedHtmlUrl(guest->bridge_policy, html)
                     : url;
    browser->GetMainFrame()->LoadURL(guest->url);
    return true;
  }
  if (operation == "reload") {
    if (payload.Bool("ignoreCache", false)) {
      browser->ReloadIgnoreCache();
    } else {
      browser->Reload();
    }
    return true;
  }
  if (operation == "goBack") {
    if (!browser->CanGoBack()) {
      *error = "guest cannot go back";
      return false;
    }
    browser->GoBack();
    return true;
  }
  if (operation == "goForward") {
    if (!browser->CanGoForward()) {
      *error = "guest cannot go forward";
      return false;
    }
    browser->GoForward();
    return true;
  }
  if (operation == "setZoom") {
    guest->zoom = ClampGuestZoom(payload.Number("factor", 1.0));
    browser->GetHost()->SetZoomLevel(GuestZoomLevel(guest->zoom));
    *response = GuestInfoJson(*guest);
    return true;
  }
  if (operation == "executeJavaScript") {
    const std::string code = payload.String("code");
    if (code.empty()) {
      *error = "guest.executeJavaScript requires `code`";
      return false;
    }
    CefRefPtr<CefFrame> frame = browser->GetMainFrame();
    frame->ExecuteJavaScript(code, frame->GetURL(), 0);
    return true;
  }
  *error = "unsupported guest operation";
  return false;
}

bool Guests::HandleBridgeCommand(const std::string& command,
                                 const std::string& payload,
                                 const std::string& browser_id,
                                 const std::string& request_id) {
  const JsonObject fields = JsonObject::Parse(payload);
  if (command == "sabine.popup.open") {
    GuestCreateRequest request;
    std::string parse_error;
    if (!ParseGuestCreateRequest(fields, &request, &parse_error)) {
      owner_->ResolveBridgeResponse(browser_id, request_id, false,
                                    JsonMessage(parse_error));
      return true;
    }
    request.id = kSabinePopupGuestId;
    request.allow_bridge = false;
    request.allow_downloads = false;
    request.visible = true;
    CefRefPtr<SabineOsrHandler> self(owner_);
    Create(std::move(request), [self, browser_id, request_id](
                                   bool success, const std::string& result) {
      self->ResolveBridgeResponse(
          browser_id, request_id, success,
          success ? "{\"accepted\":true}" : JsonMessage(result));
    });
    return true;
  }
  if (command == "sabine.popup.close") {
    DismissPopup();
    owner_->ResolveBridgeResponse(browser_id, request_id, true, "{}");
    return true;
  }
  if (!IsGuestBridgeCommand(command)) {
    return false;
  }

  const std::string operation = GuestOperationName(command, kGuestBridgePrefix);
  if (operation == "create") {
    GuestCreateRequest request;
    std::string error;
    if (!ParseGuestCreateRequest(fields, &request, &error)) {
      owner_->ResolveBridgeResponse(browser_id, request_id, false,
                                    JsonMessage(error));
      return true;
    }
    if (request.id.empty()) {
      request.id = NextId();
    }
    CefRefPtr<SabineOsrHandler> self(owner_);
    Create(std::move(request), [self, browser_id, request_id](
                                   bool success, const std::string& result) {
      self->ResolveBridgeResponse(browser_id, request_id, success,
                                  success ? result : JsonMessage(result));
    });
    return true;
  }
  if (operation == "capturePreview") {
    const std::string id = fields.String("id");
    GuestView* guest = registry_.Find(id);
    if (!guest || !guest->browser || !guest->ShownToPage()) {
      owner_->ResolveBridgeResponse(browser_id, request_id, false,
                                    JsonMessage("unknown guest id"));
      return true;
    }
    if (!guest->visible || owner_->view_hidden_ || registry_.Covered()) {
      owner_->ResolveBridgeResponse(
          browser_id, request_id, false,
          JsonMessage("guest browser is not visible"));
      return true;
    }
    const int message_id = ++g_next_capture_id;
    CefRefPtr<GuestCaptureObserver> observer(
        new GuestCaptureObserver(owner_, browser_id, request_id, message_id));
    CefRefPtr<CefBrowserHost> host = guest->browser->GetHost();
    observer->Hold(host->AddDevToolsMessageObserver(observer));
    CefRefPtr<CefDictionaryValue> params = CefDictionaryValue::Create();
    params->SetString("format", "png");
    if (host->ExecuteDevToolsMethod(message_id, "Page.captureScreenshot",
                                    params) == 0) {
      observer->FailNow("failed to request guest capture");
    }
    return true;
  }
  std::string response;
  std::string error;
  if (!RunOperation(operation, fields, &response, &error)) {
    owner_->ResolveBridgeResponse(browser_id, request_id, false,
                                  JsonMessage(error));
    return true;
  }
  owner_->ResolveBridgeResponse(browser_id, request_id, true, response);
  return true;
}

void Guests::ApplyHostControl(const std::string& command,
                              const std::string& value) {
  CEF_REQUIRE_UI_THREAD();
  const std::string operation =
      GuestOperationName(command, kGuestHostControlPrefix);
  if (operation.empty()) {
    return;
  }
  const JsonObject fields = JsonObject::Parse(value);
  if (operation == "create") {
    GuestCreateRequest request;
    std::string error;
    if (!ParseGuestCreateRequest(fields, &request, &error)) {
      std::cerr << "guest.create failed: " << error << std::endl;
      return;
    }
    if (request.id.empty()) {
      request.id = NextId();
    }
    Create(std::move(request), [](bool success, const std::string& result) {
      if (!success) {
        std::cerr << "guest.create failed: " << result << std::endl;
      }
    });
    return;
  }
  std::string response;
  std::string error;
  if (!RunOperation(operation, fields, &response, &error)) {
    std::cerr << "guest." << operation << " failed: " << error << std::endl;
  }
}
