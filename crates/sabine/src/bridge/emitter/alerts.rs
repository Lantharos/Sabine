use std::{
    future::Future,
    pin::Pin,
    task::{Context, Poll},
};

use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

use super::BridgeEventEmitter;
use super::dialogs::{DialogInput, MessageDialog};
use super::lock;
use crate::WindowId;

/// The most buttons an alert has.
pub const ALERT_BUTTON_LIMIT: usize = 6;

/// A question or a notice with buttons, shown as the desktop's own alert
/// where it has one, as a sheet on its window or on its own, and drawn by
/// Sabine over the window's page elsewhere.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Alert {
    pub title: String,
    pub message: String,
    /// One to six buttons, in the order they show.
    pub buttons: Vec<AlertButton>,
    /// A line of text to ask for.
    pub field: Option<DialogInput>,
    /// Text people can open under the message, such as logs or an error.
    pub details: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlertButton {
    pub label: String,
    #[serde(default)]
    pub role: AlertRole,
}

/// What a button does, which decides how it looks and which key picks it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AlertRole {
    #[default]
    Normal,
    /// The main answer, drawn in the accent color and picked with Enter.
    Default,
    /// The answer that changes nothing, picked with Escape.
    Cancel,
    /// An answer that loses something, drawn as a warning and never the
    /// highlighted choice.
    Destructive,
}

/// The button someone picked, by its index, and the field's text when the
/// alert asked for some.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlertAnswer {
    pub index: usize,
    pub field: Option<String>,
}

impl Alert {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            ..Self::default()
        }
    }

    pub fn message(mut self, message: impl Into<String>) -> Self {
        self.message = message.into();
        self
    }

    pub fn button(mut self, label: impl Into<String>, role: AlertRole) -> Self {
        self.buttons.push(AlertButton {
            label: label.into(),
            role,
        });
        self
    }

    /// Asks for a line of text, starting with `value` selected.
    pub fn field(mut self, value: impl Into<String>, placeholder: impl Into<String>) -> Self {
        self.field = Some(DialogInput {
            value: value.into(),
            placeholder: placeholder.into(),
        });
        self
    }

    pub fn details(mut self, details: impl Into<String>) -> Self {
        self.details = Some(details.into());
        self
    }

    /// Whether the alert can show: one to six buttons, with at most one
    /// default and one cancel button.
    pub fn validate(&self) -> Result<(), String> {
        if self.buttons.is_empty() {
            return Err("an alert needs at least one button".into());
        }
        if self.buttons.len() > ALERT_BUTTON_LIMIT {
            return Err(format!(
                "an alert has at most {ALERT_BUTTON_LIMIT} buttons, not {}",
                self.buttons.len()
            ));
        }
        for role in [AlertRole::Default, AlertRole::Cancel] {
            if self
                .buttons
                .iter()
                .filter(|button| button.role == role)
                .count()
                > 1
            {
                return Err(format!("an alert has at most one {role:?} button"));
            }
        }
        Ok(())
    }

    pub fn role_button(&self, role: AlertRole) -> Option<usize> {
        self.buttons.iter().position(|button| button.role == role)
    }
}

impl From<&MessageDialog> for Alert {
    /// The dialog's buttons with their roles, a destructive button never
    /// being the highlighted one. A dialog without buttons has a single OK.
    fn from(dialog: &MessageDialog) -> Self {
        let labels = if dialog.buttons.is_empty() {
            vec!["OK".to_owned()]
        } else {
            dialog.buttons.clone()
        };
        let buttons = labels
            .into_iter()
            .enumerate()
            .map(|(index, label)| AlertButton {
                label,
                role: if dialog.destructive_button == Some(index) {
                    AlertRole::Destructive
                } else if index == dialog.default_button {
                    AlertRole::Default
                } else if index == dialog.cancel_button {
                    AlertRole::Cancel
                } else {
                    AlertRole::Normal
                },
            })
            .collect();
        Self {
            title: dialog.title.clone(),
            message: dialog.message.clone(),
            buttons,
            field: dialog.input.clone(),
            details: None,
        }
    }
}

/// Resolves to the answer of an alert, or to `None` when it went away
/// unanswered: Escape without a cancel button, or its window closing.
pub struct AlertReply {
    pub(super) answer: Option<oneshot::Receiver<Option<AlertAnswer>>>,
}

impl Future for AlertReply {
    type Output = Option<AlertAnswer>;

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        match self.answer.as_mut() {
            Some(answer) => Pin::new(answer)
                .poll(context)
                .map(|answer| answer.ok().flatten()),
            None => Poll::Ready(None),
        }
    }
}

/// What the app asks a window host to show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct AlertRequest {
    pub(crate) id: u64,
    #[serde(flatten)]
    pub(crate) alert: Alert,
    /// Whether the alert stands on its own rather than on the window.
    #[serde(default)]
    pub(crate) standalone: bool,
}

impl BridgeEventEmitter {
    /// Shows `alert` on `window`, or on its own without one. Where the
    /// desktop has no alerts of its own, an alert without a window shows
    /// over the window in front, and resolves to `None` when no window is
    /// open.
    pub fn alert(&self, window: Option<WindowId>, alert: &Alert) -> Result<AlertReply, String> {
        alert.validate()?;
        let target = window.or_else(|| lock(&self.targets).front());
        Ok(AlertReply {
            answer: target.and_then(|target| self.send_alert(target, alert, window.is_none())),
        })
    }

    pub(super) fn send_alert(
        &self,
        window: WindowId,
        alert: &Alert,
        standalone: bool,
    ) -> Option<oneshot::Receiver<Option<AlertAnswer>>> {
        let (sender, answer) = oneshot::channel();
        let id = lock(&self.dialogs).wait(window, sender);
        let request = AlertRequest {
            id,
            alert: alert.clone(),
            standalone,
        };
        let Ok(request) = serde_json::to_string(&request) else {
            lock(&self.dialogs).forget(id);
            return None;
        };
        if self.host_control(Some(window), "dialog", &request) {
            Some(answer)
        } else {
            lock(&self.dialogs).forget(id);
            None
        }
    }
}
