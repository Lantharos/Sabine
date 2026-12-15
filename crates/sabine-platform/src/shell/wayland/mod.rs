//! The windows of a Wayland desktop, straight on the compositor's
//! protocols.

mod cursor;
mod display;
mod dnd;
mod event_loop;
mod output;
mod protocols;
mod seat;
mod state;
mod window;

pub(super) use cursor::CustomCursor;

pub use event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
pub use window::{WeakWindow, Window};
