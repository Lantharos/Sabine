//! Sabine's windows, their event loop and the input they receive, in
//! Sabine's own terms. Each desktop's windowing system sits behind these
//! types.

mod app;
mod dnd;
mod event;
mod ime;
mod keyboard;
mod monitor;
#[cfg(target_os = "linux")]
mod wayland;
mod window;
#[cfg(not(target_os = "linux"))]
mod winit;

#[cfg(target_os = "linux")]
use self::wayland as backend;
#[cfg(not(target_os = "linux"))]
use self::winit as backend;

pub use cursor_icon::CursorIcon;
pub use dpi;

pub use app::App;
pub use backend::{ActiveEventLoop, EventLoop, EventLoopProxy, WeakWindow, Window};
#[cfg(target_os = "linux")]
pub use dnd::MimeData;
pub use dnd::{DndAction, DragData, DragIcon, DragId, DragKind, OutgoingDrag};
pub use event::{
    ButtonSource, DeviceEvent, ElementState, FingerId, Force, Ime, MouseButton, MouseScrollDelta,
    PointerKind, PointerSource, TabletToolButton, TabletToolData, TabletToolKind, TabletToolTilt,
    WindowEvent,
};
pub use ime::{ImeHint, ImePurpose, ImeState, ImeSurrounding};
pub use keyboard::{Key, KeyCode, KeyEvent, ModifiersState, NamedKey};
pub use monitor::Monitor;
#[cfg(target_os = "linux")]
pub use window::OverlayPlacement;
pub use window::{
    ActivationToken, CustomCursor, ResizeDirection, Theme, UserAttention, WindowAnchor,
    WindowAttributes, WindowIcon, WindowId, WindowLevel,
};
