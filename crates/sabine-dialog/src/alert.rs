//! Sabine's prompts and notices as the system's own alerts.

use std::sync::mpsc;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSApplication, NSApplicationActivationPolicy, NSFont,
    NSFontWeightRegular, NSRunningApplication, NSScrollView, NSTextView,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};

use crate::{Failure, IconHook, Prompt, diagnostics};

const DETAILS_SIZE: NSSize = NSSize::new(420.0, 160.0);

/// Asks `prompt`, and returns whether its confirm button was chosen.
pub fn confirm(prompt: Prompt) -> Result<bool, String> {
    let alert = new_alert(&prompt.title, &prompt.body)?;
    let (first, second) = if prompt.cancel_by_default {
        (&prompt.cancel, &prompt.confirm)
    } else {
        (&prompt.confirm, &prompt.cancel)
    };
    alert.addButtonWithTitle(&NSString::from_str(first));
    let second = alert.addButtonWithTitle(&NSString::from_str(second));
    if prompt.cancel_by_default {
        second.setHasDestructiveAction(true);
    } else {
        second.setKeyEquivalent(&NSString::from_str("\u{1b}"));
    }
    let first_chosen = alert.runModal() == NSAlertFirstButtonReturn;
    Ok(first_chosen != prompt.cancel_by_default)
}

/// Tells people something, with a single button to close it.
pub fn show_notice(title: &str, message: &str, _icon: IconHook) -> Result<(), String> {
    let alert = new_alert(title, message)?;
    alert.addButtonWithTitle(&NSString::from_str("OK"));
    alert.runModal();
    Ok(())
}

/// Says something went wrong, with the error and recent activity from
/// Sabine's logs among its details, and returns whether people chose to open
/// the app again.
pub fn show_failure(failure: Failure) -> Result<bool, String> {
    let message = if failure.reopen {
        "Something went wrong. Opening it again usually works."
    } else {
        "Something went wrong."
    };
    let alert = new_alert(failure.title, message)?;
    let main_thread = MainThreadMarker::from(&*alert);
    if failure.reopen {
        alert.addButtonWithTitle(&NSString::from_str("Open Again"));
        alert
            .addButtonWithTitle(&NSString::from_str("Close"))
            .setKeyEquivalent(&NSString::from_str("\u{1b}"));
    } else {
        alert.addButtonWithTitle(&NSString::from_str("Close"));
    }
    let show_logs = alert.addButtonWithTitle(&NSString::from_str("Show Logs"));
    let opener = LogsOpener::new(main_thread, alert.clone(), message.to_owned());
    unsafe {
        show_logs.setTarget(Some(&opener as &AnyObject));
        show_logs.setAction(Some(sel!(openLogs:)));
    }
    alert.setAccessoryView(Some(&details_view(
        main_thread,
        &diagnostics::details(failure.error),
    )));
    let chosen = alert.runModal();
    Ok(failure.reopen && chosen == NSAlertFirstButtonReturn)
}

/// An alert in front of the other apps, which this process may have no
/// window of its own to show it over.
fn new_alert(title: &str, message: &str) -> Result<Retained<NSAlert>, String> {
    let main_thread = MainThreadMarker::new()
        .ok_or_else(|| "Sabine's alerts can only show from the main thread".to_owned())?;
    let app = NSApplication::sharedApplication(main_thread);
    if NSRunningApplication::currentApplication()
        .bundleIdentifier()
        .is_none()
    {
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    }
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    let alert = NSAlert::new(main_thread);
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(message));
    Ok(alert)
}

/// A read-only log of fixed size, so long logs scroll instead of growing the
/// alert.
fn details_view(main_thread: MainThreadMarker, text: &str) -> Retained<NSScrollView> {
    let scroll = NSTextView::scrollableTextView(main_thread);
    scroll.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), DETAILS_SIZE));
    let view = scroll
        .documentView()
        .and_then(|view| view.downcast::<NSTextView>().ok())
        .expect("a scrollable text view holds a text view");
    view.setEditable(false);
    view.setSelectable(true);
    view.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(
        NSFont::smallSystemFontSize(),
        unsafe { NSFontWeightRegular },
    )));
    view.setString(&NSString::from_str(text));
    scroll
}

struct Opening {
    alert: Retained<NSAlert>,
    message: String,
}

define_class!(
    /// Opens the logs from the alert's button, keeping the alert up.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SabineLogsOpener"]
    #[ivars = Opening]
    struct LogsOpener;

    unsafe impl NSObjectProtocol for LogsOpener {}

    impl LogsOpener {
        #[unsafe(method(openLogs:))]
        fn open_logs(&self, _sender: &AnyObject) {
            if let Err(error) = open_logs() {
                let opening = self.ivars();
                let message = format!("{}\n\n{error}", opening.message);
                opening
                    .alert
                    .setInformativeText(&NSString::from_str(&message));
                opening.alert.layout();
            }
        }
    }
);

impl LogsOpener {
    fn new(
        main_thread: MainThreadMarker,
        alert: Retained<NSAlert>,
        message: String,
    ) -> Retained<Self> {
        let this = Self::alloc(main_thread).set_ivars(Opening { alert, message });
        unsafe { msg_send![super(this), init] }
    }
}

fn open_logs() -> Result<(), String> {
    let (sender, opened) = mpsc::channel();
    diagnostics::open_logs(move |result| {
        let _ = sender.send(result);
    })?;
    opened.recv().map_err(|error| error.to_string())?
}
