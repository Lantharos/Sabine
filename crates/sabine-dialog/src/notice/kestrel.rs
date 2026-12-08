//! Notices Kestrel draws as alerts of their own, in place of Sabine's
//! window.

use std::sync::mpsc;

use sabine_platform::{KestrelAlert, KestrelAlertRole};

use super::Notice;
use crate::card::Role;
use crate::diagnostics;

/// Asks Kestrel for `notice` and returns the button chosen, or `None` when
/// the compositor draws no alerts. Showing the logs keeps the notice up.
pub(super) fn ask(notice: &Notice) -> Option<Option<usize>> {
    let mut message = notice.message.clone();
    loop {
        let answer = KestrelAlert {
            title: &notice.title,
            message: &message,
            buttons: notice
                .buttons
                .iter()
                .zip(&notice.roles)
                .map(|(label, role)| (label.as_str(), kestrel_role(*role)))
                .collect(),
            field: None,
            details: notice.details.as_deref(),
        }
        .ask_alone()?;
        let chosen = answer.map(|(index, _)| index);
        if chosen.is_none() || chosen != notice.logs_button {
            return Some(chosen);
        }
        if let Err(error) = open_logs() {
            message = error;
        }
    }
}

fn open_logs() -> Result<(), String> {
    let (sender, opened) = mpsc::channel();
    diagnostics::open_logs(move |result| {
        let _ = sender.send(result);
    })?;
    opened.recv().map_err(|error| error.to_string())?
}

fn kestrel_role(role: Role) -> KestrelAlertRole {
    match role {
        Role::Normal => KestrelAlertRole::Normal,
        Role::Default => KestrelAlertRole::Default,
        Role::Cancel => KestrelAlertRole::Cancel,
        Role::Destructive => KestrelAlertRole::Destructive,
    }
}
