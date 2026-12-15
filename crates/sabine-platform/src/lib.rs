#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
compile_error!("Sabine supports Linux, macOS, and Windows desktop targets");

mod display;
#[cfg(target_os = "linux")]
mod linux;
pub mod shell;
mod shortcut_inhibit;
mod window;

pub use display::{Display, DisplayRect, DisplayWatcher, displays};
#[cfg(target_os = "linux")]
pub use linux::{ForeignParent, ParentWindow};
pub use shortcut_inhibit::ShortcutInhibitor;
#[cfg(target_os = "windows")]
pub use shortcut_inhibit::SystemKey;
pub use window::{
    BackdropMaterial, BackdropPreference, BackdropRole, WindowBackdrop, WindowBackgroundEffect,
    WindowChrome, WindowEffect, WindowInsets, WindowOptions, WindowRegion, WindowRegionAdaptive,
    WindowRegionRect, WindowRegions,
};
#[cfg(target_os = "windows")]
pub use window::{CloakWatch, Taskbar};
#[cfg(target_os = "linux")]
pub use window::{
    CompositorSupport, KestrelAlert, KestrelAlertRole, KestrelAlerts, KestrelAnswer, ShownAlert,
    WindowPlacement, compositor_support,
};
#[cfg(target_os = "macos")]
pub use window::{ControlsOverlay, controls_overlay};
