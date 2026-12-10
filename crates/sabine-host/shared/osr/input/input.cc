#include "osr/handler.h"

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstdlib>
#include <string>

#include "common/json.h"
#include "include/wrapper/cef_helpers.h"
#include "osr/browser/screen.h"
#include "osr/common/strings.h"
#include "osr/guest/events.h"
#include "osr/input/intercept.h"
#include "osr/input/ime.h"
#include "osr/input/key_codes.h"
#include "sabine_mouse_navigation_js.h"

using namespace sabine_osr;

void SabineOsrHandler::CompleteQueuedControl(size_t bytes) {
  transport_.CompleteQueued(bytes);
}

void SabineOsrHandler::HandleQueuedControl(
    const std::string& line,
    const std::optional<std::string>& body) {
  CEF_REQUIRE_UI_THREAD();
  if (!transport_.closed()) {
    HandleControlLine(line, body);
  }
}

void SabineOsrHandler::HandleLatestControl(CefRefPtr<LatestControl> control) {
  CEF_REQUIRE_UI_THREAD();
  const std::string line = control->Take();
  if (!transport_.closed()) {
    HandleControlLine(line);
  }
}

void SabineOsrHandler::HandlePendingResize() {
  CEF_REQUIRE_UI_THREAD();
  const std::string line = transport_.TakeResize();
  if (!line.empty()) {
    HandleControlLine(line);
  }
}

void SabineOsrHandler::HandleControlLine(
    const std::string& line,
    const std::optional<std::string>& body) {
  CEF_REQUIRE_UI_THREAD();
  std::string browser_id;
  std::string request_id;
  std::string name_json;
  std::string payload;
  std::string command;
  std::string value;
  bool ok = false;
  if (ParseBridgeResponse(line, &browser_id, &request_id, &ok, &payload)) {
    ResolveBridgeResponse(browser_id, request_id, ok, payload, body);
    return;
  }
  if (ParseBridgeEvent(line, &name_json, &payload)) {
    EmitBridgeEvent(name_json, payload, body);
    return;
  }
  if (ParseHostControl(line, &command, &value)) {
    ApplyHostControl(command, value);
    return;
  }
  const auto parts = Split(line, '\t');
  if (parts.size() == 2 && parts[0] == "accel_release") {
    ReleaseAcceleratedFrame(std::strtoull(parts[1].c_str(), nullptr, 10));
    return;
  }
  if (parts.size() >= 2 && parts[0] == "file_dialog") {
    dialogs_->FinishFileDialog(parts);
    return;
  }
  if (parts.size() == 7 && parts[0] == "print_document") {
    OpenPrintDocument(parts);
    return;
  }
#if defined(OS_LINUX)
  if (parts.size() >= 2 && parts[0] == "print_dialog") {
    print_dialogs_->FinishDialog(parts);
    return;
  }
  if (parts.size() == 2 && parts[0] == "print_job") {
    print_dialogs_->FinishJob(parts);
    return;
  }
#endif
  if (parts.size() == 3 && parts[0] == "permission") {
    permissions_.Finish(
        static_cast<uint32_t>(std::strtoul(parts[1].c_str(), nullptr, 10)),
        parts[2] == "1");
    return;
  }
  if (parts.size() >= 3 && parts[0] == "js_dialog") {
    dialogs_->FinishJsDialog(parts);
    return;
  }
  if (parts.size() == 2 && parts[0] == "menu_accelerators") {
    menu_accelerators_ =
        ParseKeyChords(JsonObject::Parse(parts[1]).Strings("accelerators"));
    return;
  }
  if (parts.size() == 2 && parts[0] == "pen") {
    EmitPrimaryEvent("pen.state", parts[1]);
    return;
  }
  if (parts.size() == 2 && parts[0] == "rotate") {
    EmitPrimaryEvent("touchpad.rotate", parts[1]);
    return;
  }
  if (parts.size() == 3 && parts[0] == "paint_release") {
    ReleaseSharedPaint(
        static_cast<uint32_t>(std::strtoul(parts[1].c_str(), nullptr, 10)),
        static_cast<uint32_t>(std::strtoul(parts[2].c_str(), nullptr, 10)));
    return;
  }
#if defined(OS_WIN)
  if (parts.size() == 1 && parts[0] == "direct_rebind") {
    accelerated_.RebindDirect();
    RepaintAll();
    return;
  }
#endif
  if (parts.empty() || !browser_) {
    return;
  }
  if (TryHandleScreenOriginControl(this, parts)) {
    return;
  }
  CefRefPtr<CefBrowser> target_browser = browser_;
  GuestView* pointer_guest = nullptr;
  double pointer_zoom = 1.0;
  double pointer_x =
      parts.size() >= 3 ? std::strtod(parts[1].c_str(), nullptr) : 0;
  double pointer_y =
      parts.size() >= 3 ? std::strtod(parts[2].c_str(), nullptr) : 0;
  const bool pointer_event =
      parts[0] == "mouse_move" || parts[0] == "mouse_click" ||
      parts[0] == "mouse_wheel" || parts[0] == "mouse_navigation" ||
      parts[0] == "touch";
  const bool over_page_popup =
      popup_shown_ &&
      popup_rect_.Contains(static_cast<int>(std::floor(pointer_x)),
                           static_cast<int>(std::floor(pointer_y)));
  if (pointer_event && !over_page_popup) {
    pointer_guest = guests_.TopmostAt(pointer_x, pointer_y);
    if (pointer_guest && pointer_guest->browser) {
      target_browser = pointer_guest->browser;
      const GuestPoint point = pointer_guest->FromView(pointer_x, pointer_y);
      pointer_x = point.x;
      pointer_y = point.y;
      pointer_zoom = pointer_guest->page_zoom;
      if (parts[0] == "mouse_click") {
        guests_.Focus(pointer_guest->id);
      }
    } else if (parts[0] == "mouse_click") {
      guests_.DismissPopup();
      guests_.Focus(std::string());
    }
  } else if ((parts[0] == "key" || parts[0] == "edit" ||
              parts[0].rfind("ime_", 0) == 0) &&
             !guests_.focused_id().empty()) {
    GuestView* guest = guests_.Focused();
    if (guest && guest->browser) {
      target_browser = guest->browser;
    }
  }
  const int mouse_x = static_cast<int>(std::floor(pointer_x));
  const int mouse_y = static_cast<int>(std::floor(pointer_y));
  CefRefPtr<CefBrowserHost> host = target_browser->GetHost();
  if (parts[0] == "edit" && parts.size() == 2) {
    RunMenuEdit(target_browser, parts[1]);
    return;
  }
  if (parts[0] == "repaint") {
#if defined(OS_WIN)
    accelerated_.NotifyDirectOnNextFrame();
#endif
    RepaintAll();
    return;
  }
  if (parts[0] == "accessibility" && parts.size() == 2) {
    accessibility_->Enable(browser_, parts[1] == "1");
    return;
  }
  if (parts[0] == "accessibility_action") {
    accessibility_->Perform(browser_, parts);
    return;
  }
  if (parts[0] == "capture_lost") {
    host->SendCaptureLostEvent();
    return;
  }
  if (parts[0] == "ime_delete" && parts.size() >= 3) {
    const int target_browser_id = target_browser->GetIdentifier();
    CefRefPtr<CefFrame> frame = target_browser->GetMainFrame();
    const auto ime_frame = ime_.frames.find(target_browser_id);
    if (ime_frame != ime_.frames.end()) {
      frame = ime_frame->second;
    }
    const uint32_t start =
        static_cast<uint32_t>(std::strtoul(parts[1].c_str(), nullptr, 10));
    const uint32_t end =
        static_cast<uint32_t>(std::strtoul(parts[2].c_str(), nullptr, 10));
    if (start <= end) {
      const std::string script =
          "window.__sabineImeDelete&&window.__sabineImeDelete(" +
          std::to_string(start) + "," + std::to_string(end) + ");";
      frame->ExecuteJavaScript(script, frame->GetURL(), 0);
    }
    return;
  }
  if (TryHandleImeControl(host, parts) || TryHandleDragControl(parts)) {
    return;
  }
  if (parts[0] == "resize" && parts.size() >= 4) {
#if defined(OS_WIN)
    accelerated_.NotifyDirectOnNextFrame();
#endif
    const int width = std::max(1, std::atoi(parts[1].c_str()));
    const int height = std::max(1, std::atoi(parts[2].c_str()));
    const float scale = std::max(0.25f, std::strtof(parts[3].c_str(), nullptr));
    if (width == width_ && height == height_ && scale == scale_) {
      host->Invalidate(PET_VIEW);
      return;
    }
    host->NotifyMoveOrResizeStarted();
    width_ = width;
    height_ = height;
    scale_ = scale;
    host->NotifyScreenInfoChanged();
    host->WasResized();
    host->Invalidate(PET_VIEW);
    guests_.NotifyScreenInfo();
  } else if (parts[0] == "mouse_move" && parts.size() >= 5) {
    CefMouseEvent event;
    event.x = mouse_x;
    event.y = mouse_y;
    event.modifiers = std::strtoul(parts[3].c_str(), nullptr, 10);
    host->SendMouseMoveEvent(event, std::atoi(parts[4].c_str()) != 0);
  } else if (parts[0] == "mouse_click" && parts.size() >= 7) {
    CefMouseEvent event;
    event.x = mouse_x;
    event.y = mouse_y;
    const auto button = MouseButtonFromString(parts[3]);
    event.modifiers = std::strtoul(parts[4].c_str(), nullptr, 10);
    const bool up = std::atoi(parts[5].c_str()) != 0;
    const int click_count = std::max(1, std::atoi(parts[6].c_str()));
    host->SendMouseClickEvent(event, button, up, click_count);
  } else if (parts[0] == "mouse_navigation" && parts.size() >= 5) {
    const double zoom = std::pow(1.2, host->GetZoomLevel());
    const std::string script =
        std::string("(") + SABINE_MOUSE_NAVIGATION_JS_RAW + ")(" +
        std::to_string(pointer_x / zoom) + "," +
        std::to_string(pointer_y / zoom) + "," +
        std::to_string(std::atoi(parts[3].c_str())) + "," +
        std::to_string(std::strtoul(parts[4].c_str(), nullptr, 10)) + ");";
    CefRefPtr<CefFrame> frame = target_browser->GetMainFrame();
    frame->ExecuteJavaScript(script, frame->GetURL(), 0);
  } else if (parts[0] == "mouse_wheel" && parts.size() >= 6) {
    const double dx = std::atof(parts[3].c_str());
    const double dy = std::atof(parts[4].c_str());
    const uint32_t modifiers = std::strtoul(parts[5].c_str(), nullptr, 10);
    if (pointer_guest && pointer_guest->intercept_horizontal_wheel &&
        IsPredominantlyHorizontalWheel(dx, dy)) {
      EmitPrimaryEvent("guest.wheel",
                       GuestWheelJson(pointer_guest->id, dx, dy, modifiers));
      return;
    }
    CefMouseEvent event;
    event.x = mouse_x;
    event.y = mouse_y;
    event.modifiers = modifiers;
    host->SendMouseWheelEvent(event,
                              static_cast<int>(std::lround(dx / pointer_zoom)),
                              static_cast<int>(std::lround(dy / pointer_zoom)));
  } else if (parts[0] == "touch" && parts.size() >= 8) {
    CefTouchEvent event;
    event.x = static_cast<float>(pointer_x);
    event.y = static_cast<float>(pointer_y);
    event.id = std::atoi(parts[3].c_str());
    const std::string& phase = parts[4];
    event.type = phase == "pressed"    ? CEF_TET_PRESSED
                 : phase == "moved"    ? CEF_TET_MOVED
                 : phase == "released" ? CEF_TET_RELEASED
                                       : CEF_TET_CANCELLED;
    event.pressure =
        std::clamp(static_cast<float>(std::atof(parts[5].c_str())), 0.0f, 1.0f);
    const std::string& pointer_type = parts[6];
    event.pointer_type = pointer_type == "pen"       ? CEF_POINTER_TYPE_PEN
                         : pointer_type == "eraser"  ? CEF_POINTER_TYPE_ERASER
                         : pointer_type == "unknown" ? CEF_POINTER_TYPE_UNKNOWN
                                                     : CEF_POINTER_TYPE_TOUCH;
    event.modifiers = std::strtoul(parts[7].c_str(), nullptr, 10);
    host->SendTouchEvent(event);
  } else if (parts[0] == "key" && parts.size() >= 6) {
    const bool pressed = std::atoi(parts[1].c_str()) != 0;
    const std::string key = DecodeControlComponent(parts[2]);
    const std::string text = DecodeControlComponent(parts[3]);
    const uint32_t modifiers = std::strtoul(parts[4].c_str(), nullptr, 10);
    const bool repeat =
        std::atoi(parts[5].c_str()) != 0 || (modifiers & kGuestModRepeat) != 0;
    const int native_key_code =
        parts.size() >= 7 ? std::atoi(parts[6].c_str()) : 0;
    GuestView* focused_guest = guests_.Focused();
    if (focused_guest && !focused_guest->intercepted_shortcuts.empty()) {
      if (const std::string* accelerator = MatchInterceptedShortcut(
              focused_guest->intercepted_shortcuts, key, modifiers)) {
        if (pressed) {
          EmitPrimaryEvent("guest.shortcut",
                           GuestShortcutJson(focused_guest->id, *accelerator,
                                             key, repeat, modifiers));
        }
        return;
      }
    }
    const int key_code = KeyCodeForName(key);
    CefKeyEvent event;
    event.type = pressed ? KEYEVENT_RAWKEYDOWN : KEYEVENT_KEYUP;
    event.modifiers = modifiers;
    event.windows_key_code = key_code;
    event.native_key_code = native_key_code;
    const std::u16string characters = CefString(text).ToString16();
    if (characters.size() == 1) {
      event.character = characters.front();
      event.unmodified_character = characters.front();
    }
    host->SendKeyEvent(event);
    if (pressed) {
      for (char16_t ch : characters) {
        CefKeyEvent char_event;
        char_event.type = KEYEVENT_CHAR;
        char_event.modifiers = modifiers;
        char_event.windows_key_code = ch;
        char_event.native_key_code = native_key_code;
        char_event.character = ch;
        char_event.unmodified_character = ch;
        host->SendKeyEvent(char_event);
      }
    }
  } else if (parts[0] == "focus" && parts.size() >= 2) {
    const bool focused = std::atoi(parts[1].c_str()) != 0;
    GuestView* guest = guests_.Focused();
    if (guest && guest->browser) {
      guest->browser->GetHost()->SetFocus(focused);
    } else {
      host->SetFocus(focused);
    }
  } else if (parts[0] == "lifecycle" && parts.size() >= 3) {
    const std::string reason =
        parts.size() >= 4 ? DecodeControlComponent(parts[3]) : "";
    ApplyLifecycle(parts[1], std::max(1, std::atoi(parts[2].c_str())), reason);
  } else if (parts[0] == "window_state" && parts.size() >= 4) {
    ApplyWindowState(parts[1] == "1", parts[2] == "1", parts[3] == "1");
  } else if (parts[0] == "toplevel" && parts.size() >= 4) {
    ApplyToplevelState(parts[1] == "1", parts[2] == "1", parts[3] == "1");
  } else if (parts[0] == "close") {
    if (close_requested_) {
      return;
    }
    close_requested_ = true;
    host->CloseBrowser(false);
  }
}
