// ☢️ WARNING: RADIOACTIVE WINDOWS SLOP BELOW ☢️
//
// DWM cloaks a window it keeps but doesn't draw, such as one on another
// virtual desktop. The window hears nothing about it; only an accessibility
// event says so. The hook is out of context, so Windows calls it from this
// thread's message loop, and it is limited to this thread's windows.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::{
    Foundation::HWND,
    System::Threading::{GetCurrentProcessId, GetCurrentThreadId},
    UI::{
        Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
        WindowsAndMessaging::{
            CHILDID_SELF, EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED, OBJID_WINDOW,
            WINEVENT_OUTOFCONTEXT,
        },
    },
};
use winit::window::Window;

struct Watch {
    window: HWND,
    on_change: Rc<dyn Fn(bool)>,
}

thread_local! {
    static WATCHES: RefCell<HashMap<isize, Watch>> = RefCell::default();
}

/// Tells when DWM cloaks or uncloaks a window, until dropped.
pub struct CloakWatch {
    hook: HWINEVENTHOOK,
}

impl CloakWatch {
    pub fn new(window: &dyn Window, on_change: impl Fn(bool) + 'static) -> Result<Self, String> {
        let RawWindowHandle::Win32(handle) = window
            .window_handle()
            .map_err(|error| error.to_string())?
            .as_raw()
        else {
            return Err("the window has no Win32 handle".to_string());
        };
        let hook = unsafe {
            SetWinEventHook(
                EVENT_OBJECT_CLOAKED,
                EVENT_OBJECT_UNCLOAKED,
                None,
                Some(cloak_event),
                GetCurrentProcessId(),
                GetCurrentThreadId(),
                WINEVENT_OUTOFCONTEXT,
            )
        };
        if hook.is_invalid() {
            return Err("could not watch the window's cloaking".to_string());
        }
        WATCHES.with_borrow_mut(|watches| {
            watches.insert(
                hook.0 as isize,
                Watch {
                    window: HWND(handle.hwnd.get() as *mut std::ffi::c_void),
                    on_change: Rc::new(on_change),
                },
            )
        });
        Ok(Self { hook })
    }
}

impl Drop for CloakWatch {
    fn drop(&mut self) {
        let _ = unsafe { UnhookWinEvent(self.hook) };
        WATCHES.with_borrow_mut(|watches| watches.remove(&(self.hook.0 as isize)));
    }
}

unsafe extern "system" fn cloak_event(
    hook: HWINEVENTHOOK,
    event: u32,
    window: HWND,
    object: i32,
    child: i32,
    _thread: u32,
    _time: u32,
) {
    if object != OBJID_WINDOW.0 || child != CHILDID_SELF as i32 {
        return;
    }
    let on_change = WATCHES.with_borrow(|watches| {
        watches
            .get(&(hook.0 as isize))
            .filter(|watch| watch.window == window)
            .map(|watch| Rc::clone(&watch.on_change))
    });
    if let Some(on_change) = on_change {
        on_change(event == EVENT_OBJECT_CLOAKED);
    }
}
