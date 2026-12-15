use std::cell::Cell;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSApplication, NSFont, NSFontWeightRegular, NSModalResponse,
    NSResponder, NSScrollView, NSStackView, NSTextField, NSTextView,
    NSUserInterfaceLayoutOrientation, NSView, NSWindow,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use sabine_platform::shell::EventLoopProxy;
use sabine_platform::shell::Window;

use super::{SheetOrigin, SheetRequest};
use crate::osr::host::native::OsrNativeHost;
use crate::{Alert, AlertAnswer, AlertRole, MenuRole};

const FIELD_SIZE: NSSize = NSSize::new(260.0, 24.0);
const DETAILS_SIZE: NSSize = NSSize::new(320.0, 140.0);

/// A dialog shown as the window's own alert sheet.
pub(super) struct OpenSheet {
    pub(super) origin: SheetOrigin,
    alert: Alert,
    standalone: bool,
    native: NativeAlert,
}

/// The alert over the window, taken down when it is dropped unanswered.
struct NativeAlert {
    alert: Retained<NSAlert>,
    field: Option<Retained<NSTextField>>,
    /// The alert's button indices in the order NSAlert added them.
    order: Vec<usize>,
    response: Rc<Cell<Option<NSModalResponse>>>,
}

impl NativeAlert {
    fn new(source: &Alert, main_thread: MainThreadMarker) -> Self {
        let alert = NSAlert::new(main_thread);
        alert.setMessageText(&NSString::from_str(&source.title));
        alert.setInformativeText(&NSString::from_str(&source.message));
        let order = macos_order(source);
        for &index in &order {
            let button = &source.buttons[index];
            let shown = alert.addButtonWithTitle(&NSString::from_str(&button.label));
            match button.role {
                AlertRole::Cancel => shown.setKeyEquivalent(&NSString::from_str("\u{1b}")),
                AlertRole::Destructive => shown.setHasDestructiveAction(true),
                AlertRole::Normal | AlertRole::Default => {}
            }
        }
        let field = source.field.as_ref().map(|input| {
            let field =
                NSTextField::textFieldWithString(&NSString::from_str(&input.value), main_thread);
            field.setPlaceholderString(Some(&NSString::from_str(&input.placeholder)));
            field.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), FIELD_SIZE));
            field
        });
        let details = source
            .details
            .as_deref()
            .map(|text| details_view(main_thread, text));
        match (&field, details) {
            (Some(field), Some(details)) => {
                let stack = NSStackView::new(main_thread);
                stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
                stack.addArrangedSubview(field);
                stack.addArrangedSubview(&details);
                stack.setFrame(NSRect::new(
                    NSPoint::new(0.0, 0.0),
                    NSSize::new(
                        DETAILS_SIZE.width,
                        DETAILS_SIZE.height + FIELD_SIZE.height + 8.0,
                    ),
                ));
                alert.setAccessoryView(Some(&stack));
            }
            (Some(field), None) => alert.setAccessoryView(Some(field)),
            (None, Some(details)) => alert.setAccessoryView(Some(&details)),
            (None, None) => {}
        }
        Self {
            alert,
            field,
            order,
            response: Rc::default(),
        }
    }

    /// Shows the alert over `window`, waking the event loop once it is
    /// answered.
    fn begin(&self, window: &NSWindow, proxy: EventLoopProxy) {
        let response = Rc::clone(&self.response);
        let handler = RcBlock::new(move |code: NSModalResponse| {
            response.set(Some(code));
            proxy.wake_up();
        });
        self.alert
            .beginSheetModalForWindow_completionHandler(window, Some(&handler));
        if let Some(field) = &self.field {
            let responder: &NSResponder = field;
            self.alert.window().makeFirstResponder(Some(responder));
        }
    }

    /// The button the alert answered with and the field's text, or `None`
    /// when it went away without one.
    fn answer(&self) -> Option<AlertAnswer> {
        let index = self
            .response
            .get()
            .and_then(|code| usize::try_from(code - NSAlertFirstButtonReturn).ok())
            .and_then(|position| self.order.get(position).copied())?;
        let field = self
            .field
            .as_ref()
            .map(|field| field.stringValue().to_string());
        Some(AlertAnswer { index, field })
    }
}

impl Drop for NativeAlert {
    fn drop(&mut self) {
        let sheet = self.alert.window();
        if let Some(parent) = sheet.sheetParent() {
            parent.endSheet(&sheet);
        }
    }
}

/// The default button first, so it sits rightmost and takes Return, then the
/// others from right to left.
fn macos_order(alert: &Alert) -> Vec<usize> {
    let default = alert.role_button(AlertRole::Default);
    default
        .into_iter()
        .chain(
            (0..alert.buttons.len())
                .rev()
                .filter(|index| Some(*index) != default),
        )
        .collect()
}

/// A read-only block of text of fixed size, so long details scroll instead
/// of growing the alert.
fn details_view(main_thread: MainThreadMarker, text: &str) -> Retained<NSScrollView> {
    let scroll = NSTextView::scrollableTextView(main_thread);
    scroll.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), DETAILS_SIZE));
    if let Some(view) = scroll
        .documentView()
        .and_then(|view| view.downcast::<NSTextView>().ok())
    {
        view.setEditable(false);
        view.setSelectable(true);
        view.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(
            NSFont::smallSystemFontSize(),
            unsafe { NSFontWeightRegular },
        )));
        view.setString(&NSString::from_str(text));
    }
    scroll
}

fn ns_window(window: &Window) -> Option<Retained<NSWindow>> {
    let Ok(RawWindowHandle::AppKit(handle)) = window.window_handle().map(|handle| handle.as_raw())
    else {
        return None;
    };
    unsafe { handle.ns_view.cast::<NSView>().as_ref() }.window()
}

impl OsrNativeHost {
    /// Shows the alert as a sheet on the window, or keeps it waiting until
    /// the window is there. An alert without a window shows on it too, since
    /// the host has no other place for it.
    pub(super) fn present_sheet(&mut self, request: SheetRequest) {
        let Some(window) = self.window.as_ref().and_then(ns_window) else {
            self.sheets.queue.push_front(request);
            return;
        };
        let native = NativeAlert::new(&request.alert, MainThreadMarker::from(&*window));
        native.begin(&window, self.proxy.clone());
        self.sheets.open = Some(OpenSheet {
            origin: request.origin,
            alert: request.alert,
            standalone: request.standalone,
            native,
        });
    }

    pub(super) fn close_sheet(&mut self) {
        self.sheets.open = None;
    }

    /// Hands on the answer of the alert someone dismissed.
    pub(in crate::osr::host) fn deliver_sheet_answer(&mut self) {
        let Some(open) = self
            .sheets
            .open
            .take_if(|open| open.native.response.get().is_some())
        else {
            return;
        };
        self.answer(open.origin, &open.alert, open.native.answer());
        self.open_next_sheet();
    }

    /// Takes the alert down with the window it hangs from, keeping its
    /// dialog for the next window.
    pub(in crate::osr::host) fn put_sheet_away(&mut self) {
        if let Some(open) = self.sheets.open.take() {
            self.sheets.queue.push_front(SheetRequest {
                origin: open.origin,
                alert: open.alert,
                standalone: open.standalone,
            });
        }
    }

    pub(in crate::osr::host) fn bring_sheet_back(&mut self) {
        if !self.sheets.is_open() {
            self.open_next_sheet();
        }
    }

    /// Runs an edit item of the app's menus on the sheet over the window,
    /// such as an alert's field, which holds the keyboard in place of the
    /// page. Returns false while no sheet is up.
    pub(in crate::osr::host) fn edit_sheet(&self, role: MenuRole) -> bool {
        let main_thread = MainThreadMarker::new().expect("the window host runs on the main thread");
        let app = NSApplication::sharedApplication(main_thread);
        if !app
            .keyWindow()
            .is_some_and(|window| window.sheetParent().is_some())
        {
            return false;
        }
        let action = match role {
            MenuRole::Undo => sel!(undo:),
            MenuRole::Redo => sel!(redo:),
            MenuRole::Cut => sel!(cut:),
            MenuRole::Copy => sel!(copy:),
            MenuRole::Paste => sel!(paste:),
            MenuRole::SelectAll => sel!(selectAll:),
            _ => return true,
        };
        unsafe { app.sendAction_to_from(action, None, None) };
        true
    }

    /// Keeps the pointer from the page while an alert is up.
    pub(in crate::osr::host) fn sheet_pointer_moved(&self, _x: f32, _y: f32) -> bool {
        self.sheets.is_open()
    }

    pub(in crate::osr::host) fn sheet_pointer_button(
        &self,
        _pressed: bool,
        _x: f32,
        _y: f32,
    ) -> bool {
        self.sheets.is_open()
    }
}

#[cfg(test)]
mod tests {
    use super::macos_order;
    use crate::{Alert, AlertRole};

    #[test]
    fn the_default_button_comes_first_and_the_rest_right_to_left() {
        let alert = Alert::new("Discard draft?")
            .button("Keep", AlertRole::Cancel)
            .button("Save", AlertRole::Default)
            .button("Discard", AlertRole::Destructive);
        assert_eq!(macos_order(&alert), [1, 2, 0]);
    }
}
