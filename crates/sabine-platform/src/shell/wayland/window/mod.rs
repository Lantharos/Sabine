mod configure;
mod controls;
mod create;
mod frame;
mod overlay;
mod state;

use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawWindowHandle,
    WaylandWindowHandle, WindowHandle,
};
use wayland_client::Proxy;

use crate::shell::WindowId;

use super::display;
use super::state::Context;

pub(super) use state::WindowState;

/// What a window shares between its handles and the event loop.
pub(super) struct WindowShared {
    pub id: WindowId,
    pub state: Mutex<WindowState>,
    pub context: Arc<Context>,
    redraw: AtomicBool,
    closed: AtomicBool,
}

impl WindowShared {
    pub fn new(state: WindowState, context: Arc<Context>) -> Self {
        Self {
            id: state.id,
            state: Mutex::new(state),
            context,
            redraw: AtomicBool::new(true),
            closed: AtomicBool::new(false),
        }
    }

    pub fn lock(&self) -> MutexGuard<'_, WindowState> {
        self.state.lock().unwrap()
    }

    pub fn request_redraw(&self) {
        if !self.redraw.swap(true, Ordering::AcqRel) {
            self.context.waker.ping();
        }
    }

    pub fn take_redraw(&self) -> bool {
        self.redraw.swap(false, Ordering::AcqRel)
    }

    pub fn wants_redraw(&self) -> bool {
        self.redraw.load(Ordering::Acquire)
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    /// Runs `change` on the window, then sends what it asked of the
    /// compositor, since it may run on any thread.
    fn send<R>(&self, change: impl FnOnce(&mut WindowState, &Context) -> R) -> R {
        let result = change(&mut self.lock(), &self.context);
        let _ = self.context.connection.flush();
        result
    }
}

struct Handle(Arc<WindowShared>);

impl Drop for Handle {
    fn drop(&mut self) {
        self.0.closed.store(true, Ordering::Release);
        self.0.context.waker.ping();
    }
}

/// A window on the desktop. Clones refer to the same window, which closes
/// once the last of them is dropped.
#[derive(Clone)]
pub struct Window(Arc<Handle>);

impl std::fmt::Debug for Window {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_tuple("Window").field(&self.id()).finish()
    }
}

/// A window that may have closed already.
#[derive(Clone, Debug)]
pub struct WeakWindow(Weak<Handle>);

impl std::fmt::Debug for Handle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_tuple("Window").field(&self.0.id).finish()
    }
}

impl WeakWindow {
    pub fn upgrade(&self) -> Option<Window> {
        self.0.upgrade().map(Window)
    }
}

impl Window {
    pub(super) fn new(shared: Arc<WindowShared>) -> Self {
        Self(Arc::new(Handle(shared)))
    }

    fn shared(&self) -> &WindowShared {
        &self.0.0
    }

    /// Refers to the window without keeping it open.
    pub fn downgrade(&self) -> WeakWindow {
        WeakWindow(Arc::downgrade(&self.0))
    }

    pub fn id(&self) -> WindowId {
        self.shared().id
    }

    pub fn request_redraw(&self) {
        self.shared().request_redraw();
    }

    pub fn scale_factor(&self) -> f64 {
        self.shared().lock().scale
    }

    pub fn surface_size(&self) -> dpi::PhysicalSize<u32> {
        self.shared().lock().surface_size()
    }

    pub(super) fn is_configured(&self) -> bool {
        self.shared().lock().is_configured()
    }

    pub(crate) fn xdg_toplevel(&self) -> Option<NonNull<c_void>> {
        let state = self.shared().lock();
        let toplevel = state.toplevel()?;
        NonNull::new(toplevel.xdg_toplevel().id().as_ptr().cast())
    }
}

fn surface_ptr(state: &WindowState) -> NonNull<c_void> {
    NonNull::new(state.surface().id().as_ptr().cast()).expect("a live surface has an object")
}

impl HasWindowHandle for Window {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let handle = WaylandWindowHandle::new(surface_ptr(&self.shared().lock()));
        // SAFETY: the surface lives as long as this handle keeps the window
        // open.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Wayland(handle)) })
    }
}

impl HasDisplayHandle for Window {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        display::handle(&self.shared().context.connection)
    }
}
