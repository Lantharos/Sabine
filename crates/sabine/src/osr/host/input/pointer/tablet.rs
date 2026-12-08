use std::{
    cell::{Cell, RefCell},
    ptr::NonNull,
    rc::Rc,
};

use block2::RcBlock;
use objc2::{rc::Retained, runtime::AnyObject};
use objc2_app_kit::{
    NSEvent, NSEventMask, NSEventSubtype, NSEventType, NSPointingDeviceType, NSView,
};
use objc2_foundation::NSInteger;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::{
    event::{
        ButtonSource, Force, MouseButton, PointerSource, TabletToolButton, TabletToolData,
        TabletToolKind, TabletToolTilt, WindowEvent,
    },
    event_loop::EventLoopProxy,
    window::Window,
};

use crate::osr::host::native::OsrNativeHost;

const MOUSE: NSEventMask = NSEventMask::LeftMouseDown
    .union(NSEventMask::LeftMouseUp)
    .union(NSEventMask::LeftMouseDragged)
    .union(NSEventMask::RightMouseDown)
    .union(NSEventMask::RightMouseUp)
    .union(NSEventMask::RightMouseDragged)
    .union(NSEventMask::OtherMouseDown)
    .union(NSEventMask::OtherMouseUp)
    .union(NSEventMask::OtherMouseDragged)
    .union(NSEventMask::MouseMoved);

/// Events winit turns into pointer moves too, which never come from a pen.
const OTHER_POINTING: NSEventMask = NSEventMask::ScrollWheel
    .union(NSEventMask::Magnify)
    .union(NSEventMask::Rotate)
    .union(NSEventMask::SmartMagnify)
    .union(NSEventMask::Pressure);

/// Tells which of the window's mouse events come from a tablet's pen, which
/// AppKit delivers as mouse events and winit reports as a mouse. AppKit hands
/// each event to the monitor right before the window handles it, so the
/// sample the monitor keeps describes the pointer events winit reports next.
/// The pen may come near over another app, so its proximity is watched
/// everywhere.
#[derive(Default)]
pub(in crate::osr::host) struct Tablet {
    monitors: Vec<Retained<AnyObject>>,
    state: Rc<TabletState>,
}

#[derive(Default)]
struct TabletState {
    tool: Cell<Option<TabletToolKind>>,
    sample: RefCell<Option<TabletToolData>>,
    left: Cell<Option<TabletToolKind>>,
}

impl Tablet {
    pub(in crate::osr::host) fn attach(&mut self, window: &dyn Window, proxy: EventLoopProxy) {
        self.detach();
        let Ok(RawWindowHandle::AppKit(handle)) =
            window.window_handle().map(|handle| handle.as_raw())
        else {
            return;
        };
        let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
        let Some(number) = view.window().map(|window| window.windowNumber()) else {
            return;
        };
        let state = Rc::clone(&self.state);
        let local_proxy = proxy.clone();
        let local = RcBlock::new(move |event: NonNull<NSEvent>| {
            if state.note(unsafe { event.as_ref() }, number) {
                local_proxy.wake_up();
            }
            event.as_ptr()
        });
        let state = Rc::clone(&self.state);
        let global = RcBlock::new(move |event: NonNull<NSEvent>| {
            if state.proximity(unsafe { event.as_ref() }) {
                proxy.wake_up();
            }
        });
        self.monitors = unsafe {
            [
                NSEvent::addLocalMonitorForEventsMatchingMask_handler(
                    MOUSE | OTHER_POINTING | NSEventMask::TabletProximity,
                    &local,
                ),
                NSEvent::addGlobalMonitorForEventsMatchingMask_handler(
                    NSEventMask::TabletProximity,
                    &global,
                ),
            ]
        }
        .into_iter()
        .flatten()
        .collect();
    }

    pub(in crate::osr::host) fn detach(&mut self) {
        for monitor in self.monitors.drain(..) {
            unsafe { NSEvent::removeMonitor(&monitor) };
        }
        self.state.sample.take();
    }

    /// Reports a mouse event that came from the pen as the pen's own.
    pub(in crate::osr::host) fn retag(&self, mut event: WindowEvent) -> WindowEvent {
        let (Some(kind), Some(data)) = (self.state.tool.get(), self.state.sample.borrow().clone())
        else {
            return event;
        };
        match &mut event {
            WindowEvent::PointerMoved { source, .. } if matches!(source, PointerSource::Mouse) => {
                *source = PointerSource::TabletTool { kind, data };
            }
            WindowEvent::PointerButton { button, .. } => {
                if let ButtonSource::Mouse(mouse) = *button
                    && let Some(tool_button) = tool_button(mouse)
                {
                    *button = ButtonSource::TabletTool {
                        kind,
                        button: tool_button,
                        data,
                    };
                }
            }
            _ => {}
        }
        event
    }
}

impl Drop for Tablet {
    fn drop(&mut self) {
        self.detach();
    }
}

impl TabletState {
    /// Returns whether the pen left, which no event of the window reports.
    fn note(&self, event: &NSEvent, window: NSInteger) -> bool {
        let kind = event.r#type();
        let mouse = MOUSE.contains(NSEventMask::from_bits_retain(1 << kind.0));
        let subtype = mouse.then(|| event.subtype());
        if kind == NSEventType::TabletProximity || subtype == Some(NSEventSubtype::TabletProximity)
        {
            return self.proximity(event);
        }
        let from_pen = subtype == Some(NSEventSubtype::TabletPoint)
            && self.tool.get().is_some()
            && event.windowNumber() == window;
        self.sample.replace(from_pen.then(|| sample(event)));
        false
    }

    fn proximity(&self, event: &NSEvent) -> bool {
        self.sample.take();
        if event.isEnteringProximity() {
            self.tool.set(match event.pointingDeviceType() {
                NSPointingDeviceType::Pen => Some(TabletToolKind::Pen),
                NSPointingDeviceType::Eraser => Some(TabletToolKind::Eraser),
                _ => None,
            });
            return false;
        }
        self.left.set(self.tool.take());
        self.left.get().is_some()
    }
}

impl OsrNativeHost {
    pub(in crate::osr::host) fn deliver_pen_left(&mut self) {
        if let Some(kind) = self.tablet.state.left.take() {
            self.pen_left(kind, self.cursor_x, self.cursor_y);
        }
    }
}

fn sample(event: &NSEvent) -> TabletToolData {
    let tilt = event.tilt();
    TabletToolData {
        force: Some(Force::Normalized(f64::from(event.pressure()))),
        tilt: Some(TabletToolTilt {
            x: degrees(tilt.x),
            y: degrees(tilt.y),
        }),
        ..TabletToolData::default()
    }
}

fn degrees(scaled: f64) -> i8 {
    (scaled.clamp(-1.0, 1.0) * 90.0).round() as i8
}

fn tool_button(button: MouseButton) -> Option<TabletToolButton> {
    match button {
        MouseButton::Left => Some(TabletToolButton::Contact),
        MouseButton::Right => Some(TabletToolButton::Barrel),
        MouseButton::Middle => Some(TabletToolButton::Other(1)),
        _ => None,
    }
}
