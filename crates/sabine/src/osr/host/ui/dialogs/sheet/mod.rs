#[cfg(target_os = "macos")]
mod alert;
#[cfg(not(target_os = "macos"))]
mod canvas;
#[cfg(not(target_os = "macos"))]
mod draw;
#[cfg(not(target_os = "macos"))]
mod field;
#[cfg(not(target_os = "macos"))]
mod input;
#[cfg(target_os = "linux")]
mod kestrel;
#[cfg(not(target_os = "macos"))]
mod layout;

use std::collections::VecDeque;
use std::io::Write;

use serde::Deserialize;

use crate::bridge::{AlertRequest, DIALOG_ANSWER_LINE, dialog_answer};
use crate::osr::host::native::OsrNativeHost;
use crate::osr::host::page::BridgeRequest;
use crate::osr::protocol::{JsDialogKind, JsDialogRequest, encode_component};
use crate::{Alert, AlertAnswer, AlertRole, MessageDialog};
#[cfg(target_os = "macos")]
use alert::OpenSheet;
#[cfg(not(target_os = "macos"))]
use field::TextField;
#[cfg(target_os = "linux")]
pub(in crate::osr::host) use kestrel::KestrelSheets;
#[cfg(not(target_os = "macos"))]
use layout::SheetLayout;
#[cfg(not(target_os = "macos"))]
use sabine_dialog::card::{Part, Role};

/// The alerts waiting to show, and the one Sabine shows over the page. A
/// sheet Sabine draws keeps the page from input until someone answers it;
/// the others wait their turn. On Kestrel, alerts go to the desktop as they
/// come, and it shows them in turn.
#[derive(Default)]
pub(in crate::osr::host) struct Sheets {
    queue: VecDeque<SheetRequest>,
    open: Option<OpenSheet>,
    #[cfg(target_os = "linux")]
    pub(in crate::osr::host) kestrel: KestrelSheets,
}

impl Sheets {
    /// Whether a sheet Sabine shows holds the window's input.
    pub(in crate::osr::host) fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Whether a prompt holds the input method in place of the page.
    #[cfg(not(target_os = "macos"))]
    pub(in crate::osr::host) fn holds_ime(&self) -> bool {
        self.open.as_ref().is_some_and(|open| open.field.is_some())
    }
}

/// Who waits for an alert's answer.
enum SheetOrigin {
    /// Chromium, for a page's `alert`, `confirm`, `prompt` or leave prompt.
    Js(u32),
    /// A page's `dialog` call.
    Page {
        browser_id: String,
        request_id: String,
        reply: PageReply,
    },
    /// The app, through `BridgeEventEmitter::alert` or `show_message`.
    App(u64),
}

/// How a page hears its answer.
enum PageReply {
    /// As `dialog.message` and its kin do: the button picked, its cancel
    /// button when the alert went away unanswered.
    Dialog { default: usize, cancel: usize },
    /// As `dialog.alert` does: the button and the field's text, or null.
    Alert,
}

struct SheetRequest {
    origin: SheetOrigin,
    alert: Alert,
    /// Whether the alert stands on its own rather than on the window.
    #[cfg_attr(
        target_os = "windows",
        expect(dead_code, reason = "Windows draws every alert on its window")
    )]
    standalone: bool,
}

#[cfg(not(target_os = "macos"))]
struct OpenSheet {
    origin: SheetOrigin,
    alert: Alert,
    labels: Vec<String>,
    roles: Vec<Role>,
    field: Option<TextField>,
    details_open: bool,
    focus: Part,
    hovered: Option<Part>,
    pressed: Option<Part>,
    /// Whether the pointer drags out a selection in the field.
    selecting: bool,
    layout: Option<SheetLayout>,
    /// Whether the field took the input method over from the page.
    ime_lent: bool,
    /// Whether the keyboard moved focus, which then shows around buttons.
    focus_visible: bool,
}

/// A page's `dialog.alert` request.
#[derive(Deserialize)]
struct PageAlert {
    #[serde(flatten)]
    alert: Alert,
    #[serde(default)]
    standalone: bool,
}

impl OsrNativeHost {
    pub(in crate::osr::host) fn show_js_dialog(&mut self, request: JsDialogRequest) {
        let title = match url::Url::parse(&request.origin) {
            Ok(origin) if request.guest => origin
                .host_str()
                .map_or_else(|| self.config.title.to_string(), str::to_string),
            _ => self.config.title.to_string(),
        };
        let alert = match request.kind {
            JsDialogKind::Alert => Alert::new(title)
                .message(request.message)
                .button("OK", AlertRole::Default),
            JsDialogKind::Confirm => Alert::new(title)
                .message(request.message)
                .button("Cancel", AlertRole::Cancel)
                .button("OK", AlertRole::Default),
            JsDialogKind::Prompt => Alert::new(title)
                .message(request.message)
                .button("Cancel", AlertRole::Cancel)
                .button("OK", AlertRole::Default)
                .field(request.value, ""),
            JsDialogKind::BeforeUnload => Alert::new("Leave this page?")
                .message("Changes you made may not be saved.")
                .button("Stay", AlertRole::Cancel)
                .button("Leave", AlertRole::Destructive),
            JsDialogKind::BeforeReload => Alert::new("Reload this page?")
                .message("Changes you made may not be saved.")
                .button("Cancel", AlertRole::Cancel)
                .button("Reload", AlertRole::Default),
        };
        self.queue_sheet(SheetOrigin::Js(request.id), alert, false);
    }

    /// Takes down a JavaScript dialog Chromium no longer waits for.
    pub(in crate::osr::host) fn drop_js_dialog(&mut self, id: u32) {
        self.drop_sheets(|origin| matches!(origin, SheetOrigin::Js(queued) if *queued == id));
    }

    /// Takes down the dialogs of pages whose browser went away.
    pub(in crate::osr::host) fn drop_page_sheets(&mut self) {
        self.drop_sheets(|origin| !matches!(origin, SheetOrigin::App(_)));
    }

    fn drop_sheets(&mut self, dropped: impl Fn(&SheetOrigin) -> bool) {
        self.sheets
            .queue
            .retain(|request| !dropped(&request.origin));
        #[cfg(target_os = "linux")]
        self.sheets.kestrel.drop_where(&dropped);
        if self
            .sheets
            .open
            .as_ref()
            .is_some_and(|open| dropped(&open.origin))
        {
            self.close_sheet();
            self.open_next_sheet();
        }
    }

    pub(in crate::osr::host) fn show_page_dialog(&mut self, request: &BridgeRequest) {
        match serde_json::from_str::<MessageDialog>(request.payload) {
            Ok(dialog) => {
                let alert = Alert::from(&dialog);
                let last = alert.buttons.len() - 1;
                let default = dialog.default_button.min(last);
                let cancel = dialog.cancel_button.min(last);
                self.queue_page_alert(request, alert, false, PageReply::Dialog { default, cancel });
            }
            Err(error) => self.send_bridge_response(
                request.browser_id,
                request.request_id,
                Err(error.to_string()),
            ),
        }
    }

    pub(in crate::osr::host) fn show_page_alert(&mut self, request: &BridgeRequest) {
        match serde_json::from_str::<PageAlert>(request.payload) {
            Ok(PageAlert { alert, standalone }) => {
                self.queue_page_alert(request, alert, standalone, PageReply::Alert);
            }
            Err(error) => self.send_bridge_response(
                request.browser_id,
                request.request_id,
                Err(error.to_string()),
            ),
        }
    }

    fn queue_page_alert(
        &mut self,
        request: &BridgeRequest,
        alert: Alert,
        standalone: bool,
        reply: PageReply,
    ) {
        if let Err(error) = alert.validate() {
            self.send_bridge_response(request.browser_id, request.request_id, Err(error));
            return;
        }
        let origin = SheetOrigin::Page {
            browser_id: request.browser_id.to_string(),
            request_id: request.request_id.to_string(),
            reply,
        };
        self.queue_sheet(origin, alert, standalone);
    }

    pub(in crate::osr::host) fn show_app_alert(&mut self, request: AlertRequest) {
        let origin = SheetOrigin::App(request.id);
        if request.alert.validate().is_err() {
            self.answer(origin, &request.alert, None);
            return;
        }
        self.queue_sheet(origin, request.alert, request.standalone);
    }

    fn queue_sheet(&mut self, origin: SheetOrigin, alert: Alert, standalone: bool) {
        self.sheets.queue.push_back(SheetRequest {
            origin,
            alert,
            standalone,
        });
        #[cfg(target_os = "linux")]
        if self.show_queued_on_kestrel() {
            return;
        }
        if !self.sheets.is_open() {
            self.open_next_sheet();
        }
    }

    fn open_next_sheet(&mut self) {
        let Some(request) = self.sheets.queue.pop_front() else {
            return;
        };
        self.cancel_popup_menu();
        self.send_control("capture_lost\n");
        self.present_sheet(request);
    }

    #[cfg(not(target_os = "macos"))]
    fn present_sheet(&mut self, request: SheetRequest) {
        let SheetRequest { origin, alert, .. } = request;
        let field = alert
            .field
            .as_ref()
            .map(|field| TextField::new(field.value.clone()));
        let labels = alert
            .buttons
            .iter()
            .map(|button| button.label.clone())
            .collect();
        let roles = alert
            .buttons
            .iter()
            .map(|button| card_role(button.role))
            .collect::<Vec<_>>();
        let focus = if field.is_some() {
            Part::Field
        } else {
            Part::Button(
                roles
                    .iter()
                    .position(|role| *role == Role::Default)
                    .unwrap_or_default(),
            )
        };
        self.sheets.open = Some(OpenSheet {
            focus,
            origin,
            alert,
            labels,
            roles,
            field,
            details_open: false,
            hovered: None,
            pressed: None,
            selecting: false,
            layout: None,
            ime_lent: false,
            focus_visible: false,
        });
        self.set_native_cursor(winit::cursor::CursorIcon::Default);
        self.lay_out_sheet();
        self.request_sheet_redraw();
    }

    /// Answers the open sheet with the button at `index`, or as gone
    /// unanswered.
    #[cfg(not(target_os = "macos"))]
    fn answer_sheet(&mut self, button: Option<usize>) {
        let Some(open) = self.close_sheet() else {
            return;
        };
        let field = open.field.map(|field| field.text);
        let answer = button.map(|index| AlertAnswer {
            index,
            field: field.clone(),
        });
        self.answer(open.origin, &open.alert, answer);
        self.open_next_sheet();
    }

    /// Hands whoever waits for an alert the button picked and the text
    /// entered.
    fn answer(&mut self, origin: SheetOrigin, alert: &Alert, answer: Option<AlertAnswer>) {
        match origin {
            SheetOrigin::Js(id) => {
                let accepted = answer
                    .as_ref()
                    .is_some_and(|answer| alert.buttons[answer.index].role != AlertRole::Cancel);
                let text = answer
                    .and_then(|answer| answer.field)
                    .filter(|_| accepted)
                    .unwrap_or_default();
                let text = encode_component(&text);
                self.send_control(format!("js_dialog\t{id}\t{}\t{text}\n", u8::from(accepted)));
            }
            SheetOrigin::Page {
                browser_id,
                request_id,
                reply,
            } => {
                let reply = match reply {
                    PageReply::Dialog { default, cancel } => {
                        serde_json::json!(dialog_answer(answer, default, cancel))
                    }
                    PageReply::Alert => serde_json::json!(answer),
                };
                self.send_bridge_response(&browser_id, &request_id, Ok(reply));
            }
            SheetOrigin::App(id) => {
                let mut output = std::io::stdout().lock();
                let _ = writeln!(
                    output,
                    "{DIALOG_ANSWER_LINE}\t{id}\t{}",
                    serde_json::json!(answer)
                );
                let _ = output.flush();
            }
        }
    }

    /// Takes the open sheet down, handing the page its input back.
    #[cfg(not(target_os = "macos"))]
    fn close_sheet(&mut self) -> Option<OpenSheet> {
        let open = self.sheets.open.take()?;
        if open.ime_lent {
            self.return_ime();
        }
        self.clear_native_cursor();
        self.request_sheet_redraw();
        Some(open)
    }

    #[cfg(not(target_os = "macos"))]
    fn request_sheet_redraw(&self) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn card_role(role: AlertRole) -> Role {
    match role {
        AlertRole::Normal => Role::Normal,
        AlertRole::Default => Role::Default,
        AlertRole::Cancel => Role::Cancel,
        AlertRole::Destructive => Role::Destructive,
    }
}
