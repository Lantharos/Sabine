//! Sabine's own small windows: questions and notices about what happened,
//! drawn as a card in the desktop's style.

mod app;
mod raster;

use crate::{Failure, IconHook, Prompt, diagnostics};
use app::NoticeWindow;

/// What a notice window shows and offers.
pub(super) struct Notice {
    pub(super) title: String,
    pub(super) message: String,
    pub(super) buttons: Vec<String>,
    pub(super) default_button: usize,
    pub(super) destructive_button: Option<usize>,
    /// Text people can show under the message, such as what was logged.
    pub(super) details: Option<String>,
    /// The button that opens the logs and leaves the window open.
    pub(super) logs_button: Option<usize>,
    pub(super) icon: IconHook,
}

/// Asks `prompt`, and returns whether its confirm button was chosen.
pub fn confirm(prompt: Prompt) -> Result<bool, String> {
    let chosen = NoticeWindow::run(Notice {
        title: prompt.title,
        message: prompt.body,
        buttons: vec![prompt.cancel, prompt.confirm],
        default_button: usize::from(!prompt.cancel_by_default),
        destructive_button: prompt.cancel_by_default.then_some(1),
        details: None,
        logs_button: None,
        icon: prompt.icon,
    })?;
    Ok(chosen == Some(1))
}

/// Tells people something, with a single button to close it.
pub fn show_notice(title: &str, message: &str, icon: IconHook) -> Result<(), String> {
    NoticeWindow::run(Notice {
        title: title.to_owned(),
        message: message.to_owned(),
        buttons: vec!["OK".to_owned()],
        default_button: 0,
        destructive_button: None,
        details: None,
        logs_button: None,
        icon,
    })
    .map(|_| ())
}

/// Says something went wrong, with the error and recent activity from
/// Sabine's logs among its details, and returns whether people chose to open
/// the app again.
pub fn show_failure(failure: Failure) -> Result<bool, String> {
    let (message, last) = if failure.reopen {
        (
            "Something went wrong. Opening it again usually works.",
            "Open again",
        )
    } else {
        ("Something went wrong.", "Close")
    };
    let chosen = NoticeWindow::run(Notice {
        title: failure.title.to_owned(),
        message: message.to_owned(),
        buttons: vec!["Show logs".to_owned(), last.to_owned()],
        default_button: 1,
        destructive_button: None,
        details: Some(diagnostics::details(failure.error)),
        logs_button: Some(0),
        icon: failure.icon,
    })?;
    Ok(failure.reopen && chosen == Some(1))
}
