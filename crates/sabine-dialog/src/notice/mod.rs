//! Sabine's own small windows: questions and notices about what happened,
//! drawn as a card in the desktop's style.

mod app;
#[cfg(target_os = "linux")]
mod kestrel;
mod raster;

use crate::card::Role;
use crate::{Failure, IconHook, Prompt, diagnostics};
use app::NoticeWindow;

/// What a notice window shows and offers.
pub(super) struct Notice {
    pub(super) title: String,
    pub(super) message: String,
    pub(super) buttons: Vec<String>,
    pub(super) roles: Vec<Role>,
    /// Text people can show under the message, such as what was logged.
    pub(super) details: Option<String>,
    /// The button that opens the logs and leaves the window open.
    pub(super) logs_button: Option<usize>,
    pub(super) icon: IconHook,
}

impl Notice {
    pub(super) fn default_button(&self) -> usize {
        self.roles
            .iter()
            .position(|role| *role == Role::Default)
            .unwrap_or_default()
    }
}

/// Shows `notice` as Kestrel's alert where it draws them, and in a window of
/// its own elsewhere, returning the button chosen.
fn ask(notice: Notice) -> Result<Option<usize>, String> {
    #[cfg(target_os = "linux")]
    if let Some(chosen) = kestrel::ask(&notice) {
        return Ok(chosen);
    }
    NoticeWindow::run(notice)
}

/// Asks `prompt`, and returns whether its confirm button was chosen.
pub fn confirm(prompt: Prompt) -> Result<bool, String> {
    let chosen = ask(Notice {
        title: prompt.title,
        message: prompt.body,
        buttons: vec![prompt.cancel, prompt.confirm],
        roles: if prompt.cancel_by_default {
            vec![Role::Default, Role::Destructive]
        } else {
            vec![Role::Cancel, Role::Default]
        },
        details: None,
        logs_button: None,
        icon: prompt.icon,
    })?;
    Ok(chosen == Some(1))
}

/// Tells people something, with a single button to close it.
pub fn show_notice(title: &str, message: &str, icon: IconHook) -> Result<(), String> {
    ask(Notice {
        title: title.to_owned(),
        message: message.to_owned(),
        buttons: vec!["OK".to_owned()],
        roles: vec![Role::Default],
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
    let chosen = ask(Notice {
        title: failure.title.to_owned(),
        message: message.to_owned(),
        buttons: vec!["Show logs".to_owned(), last.to_owned()],
        roles: vec![Role::Normal, Role::Default],
        details: Some(diagnostics::details(failure.error)),
        logs_button: Some(0),
        icon: failure.icon,
    })?;
    Ok(failure.reopen && chosen == Some(1))
}
