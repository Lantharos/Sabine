use std::cell::Cell;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSApplication, NSModalResponse, NSResponder, NSTextField,
    NSView, NSWindow,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::event_loop::EventLoopProxy;
use winit::window::Window;

use super::{SheetOrigin, SheetRequest};
use crate::osr::host::native::OsrNativeHost;
use crate::{MenuRole, MessageDialog};

const FIELD_SIZE: NSSize = NSSize::new(260.0, 24.0);

/// A dialog shown as the window's own alert sheet.
pub(super) struct OpenSheet {
    pub(super) origin: SheetOrigin,
    pub(super) dialog: MessageDialog,
    alert: NativeAlert,
}

/// The alert over the window, taken down when it is dropped unanswered.
struct NativeAlert {
    alert: Retained<NSAlert>,
    field: Option<Retained<NSTextField>>,
    /// The dialog's button indices in the order the alert added them.
    order: Vec<usize>,
    response: Rc<Cell<Option<NSModalResponse>>>,
}

impl NativeAlert {
    fn new(dialog: &MessageDialog, main_thread: MainThreadMarker) -> Self {
        let alert = NSAlert::new(main_thread);
        alert.setMessageText(&NSString::from_str(&dialog.title));
        alert.setInformativeText(&NSString::from_str(&dialog.message));
        let order = macos_order(dialog);
        for &index in &order {
            let button = alert.addButtonWithTitle(&NSString::from_str(&dialog.buttons[index]));
            if index == dialog.cancel_button && index != dialog.default_button {
                button.setKeyEquivalent(&NSString::from_str("\u{1b}"));
            }
            if dialog.destructive_button == Some(index) {
                button.setHasDestructiveAction(true);
            }
        }
        let field = dialog.input.as_ref().map(|input| {
            let field =
                NSTextField::textFieldWithString(&NSString::from_str(&input.value), main_thread);
            field.setPlaceholderString(Some(&NSString::from_str(&input.placeholder)));
            field.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), FIELD_SIZE));
            alert.setAccessoryView(Some(&field));
            field
        });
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

    /// The dialog's button the alert answered with, and the field's text.
    fn answer(&self, cancel: usize) -> (usize, Option<String>) {
        let button = self
            .response
            .get()
            .and_then(|code| usize::try_from(code - NSAlertFirstButtonReturn).ok())
            .and_then(|position| self.order.get(position).copied())
            .unwrap_or(cancel);
        let value = self
            .field
            .as_ref()
            .map(|field| field.stringValue().to_string());
        (button, value)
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
fn macos_order(dialog: &MessageDialog) -> Vec<usize> {
    std::iter::once(dialog.default_button)
        .chain(
            (0..dialog.buttons.len())
                .rev()
                .filter(|index| *index != dialog.default_button),
        )
        .collect()
}

fn ns_window(window: &dyn Window) -> Option<Retained<NSWindow>> {
    let Ok(RawWindowHandle::AppKit(handle)) = window.window_handle().map(|handle| handle.as_raw())
    else {
        return None;
    };
    unsafe { handle.ns_view.cast::<NSView>().as_ref() }.window()
}

impl OsrNativeHost {
    /// Shows the dialog as an alert sheet on the window, or keeps it waiting
    /// until the window is there.
    pub(super) fn present_sheet(&mut self, origin: SheetOrigin, dialog: MessageDialog) {
        let Some(window) = self.window.as_deref().and_then(ns_window) else {
            self.sheets
                .queue
                .push_front(SheetRequest { origin, dialog });
            return;
        };
        let alert = NativeAlert::new(&dialog, MainThreadMarker::from(&*window));
        alert.begin(&window, self.proxy.clone());
        self.sheets.open = Some(OpenSheet {
            origin,
            dialog,
            alert,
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
            .take_if(|open| open.alert.response.get().is_some())
        else {
            return;
        };
        let (button, value) = open.alert.answer(open.dialog.cancel_button);
        self.answer(open.origin, &open.dialog, button, value);
    }

    /// Takes the alert down with the window it hangs from, keeping its
    /// dialog for the next window.
    pub(in crate::osr::host) fn put_sheet_away(&mut self) {
        if let Some(open) = self.sheets.open.take() {
            self.sheets.queue.push_front(SheetRequest {
                origin: open.origin,
                dialog: open.dialog,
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
    use crate::MessageDialog;

    #[test]
    fn the_default_button_comes_first_and_the_rest_right_to_left() {
        let dialog = MessageDialog::new("Discard draft?")
            .buttons(["Keep", "Save", "Discard"])
            .default_button(1);
        assert_eq!(macos_order(&dialog), [1, 2, 0]);
    }
}
