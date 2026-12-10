//! Sabine's own windows: setup progress, update and uninstall prompts, and
//! notices about what went wrong, drawn in the desktop's light or dark style.

#[cfg(all(feature = "window", target_os = "macos"))]
mod alert;
#[cfg(not(target_os = "macos"))]
pub mod card;
#[cfg(feature = "window")]
mod diagnostics;
#[cfg(feature = "window")]
mod identity;
#[cfg(not(target_os = "macos"))]
pub mod look;
#[cfg(all(feature = "window", not(target_os = "macos")))]
mod notice;
#[cfg(feature = "window")]
mod palette;
#[cfg(feature = "window")]
mod progress;
#[cfg(feature = "window")]
mod text;

#[cfg(all(feature = "window", target_os = "macos"))]
pub use alert::{confirm, show_failure, show_notice};
#[cfg(feature = "window")]
pub use diagnostics::log_directory;
#[cfg(feature = "window")]
pub use identity::with_sabine_icon;
#[cfg(all(feature = "window", not(target_os = "macos")))]
pub use notice::{confirm, show_failure, show_notice};
#[cfg(feature = "window")]
pub use progress::{ProgressOutcome, ProgressState, finish, run_progress_window, set_progress};
#[cfg(feature = "window")]
pub use winit::window::WindowAttributes;

/// Gives a window its icon: the app's own when the window speaks for the app,
/// or Sabine's when it speaks for Sabine.
#[cfg(feature = "window")]
pub type IconHook = fn(WindowAttributes) -> WindowAttributes;

/// A question with two answers: `cancel` on the left, `confirm` on the right.
#[cfg(feature = "window")]
pub struct Prompt {
    pub title: String,
    pub body: String,
    pub cancel: String,
    pub confirm: String,
    /// Whether Enter chooses `cancel`, for answers that are hard to undo.
    pub cancel_by_default: bool,
    pub icon: IconHook,
}

/// Something that went wrong, told to people in a window of its own.
#[cfg(feature = "window")]
pub struct Failure<'a> {
    /// What failed, such as "Notes couldn't open".
    pub title: &'a str,
    /// The error, shown among the window's details.
    pub error: &'a str,
    pub icon: IconHook,
    /// Whether to offer opening the app again.
    pub reopen: bool,
}
