//! Sabine's own windows: setup progress, update and uninstall prompts, and
//! notices about what went wrong, drawn in the desktop's light or dark style.

#[cfg(target_os = "macos")]
mod alert;
#[cfg(not(target_os = "macos"))]
pub mod card;
#[cfg(not(target_os = "macos"))]
mod choice;
mod diagnostics;
mod identity;
#[cfg(not(target_os = "macos"))]
pub mod look;
#[cfg(not(target_os = "macos"))]
mod paint;
mod palette;
mod progress;
mod text;

#[cfg(target_os = "macos")]
pub use alert::{confirm, show_notice};
#[cfg(not(target_os = "macos"))]
pub use choice::{confirm, show_notice};
pub use diagnostics::log_directory;
pub use identity::with_sabine_icon;
pub use progress::{ProgressOutcome, ProgressState, finish, run_progress_window, set_progress};
pub use winit::window::WindowAttributes;

/// Gives a window its icon: the app's own when the window speaks for the app,
/// or Sabine's when it speaks for Sabine.
pub type IconHook = fn(WindowAttributes) -> WindowAttributes;

/// A question with two answers: `cancel` on the left, `confirm` on the right.
pub struct Prompt {
    pub title: String,
    pub body: String,
    pub cancel: String,
    pub confirm: String,
    /// Whether Enter chooses `cancel`, for answers that are hard to undo.
    pub cancel_by_default: bool,
    pub icon: IconHook,
}
