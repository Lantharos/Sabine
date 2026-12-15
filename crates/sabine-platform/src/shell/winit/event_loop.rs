use ::winit::application::ApplicationHandler;
use ::winit::event_loop::{
    ActiveEventLoop as WinitActiveEventLoop, ControlFlow, EventLoop as WinitEventLoop,
    EventLoopProxy as WinitProxy,
};

use raw_window_handle::HasDisplayHandle;

use crate::shell::{
    App, CustomCursor, DeviceEvent, DndAction, DragIcon, DragId, DragKind, Monitor, OutgoingDrag,
    WindowAttributes,
};

use super::{Window, attributes, convert, dnd, monitor};

pub struct EventLoop(WinitEventLoop);

impl EventLoop {
    /// `accessory` keeps a macOS app out of the Dock and the app switcher.
    pub fn new(
        #[cfg_attr(not(target_os = "macos"), allow(unused))] accessory: bool,
    ) -> Result<Self, String> {
        let mut builder = WinitEventLoop::builder();
        #[cfg(target_os = "linux")]
        {
            use ::winit::platform::wayland::EventLoopBuilderExtWayland;
            builder.with_reconnect(true);
        }
        #[cfg(target_os = "macos")]
        if accessory {
            use ::winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
            builder.with_activation_policy(ActivationPolicy::Accessory);
        }
        builder.build().map(Self).map_err(|error| error.to_string())
    }

    pub fn create_proxy(&self) -> EventLoopProxy {
        EventLoopProxy(self.0.create_proxy())
    }

    /// Runs `app` until it exits the loop. The loop can run again after.
    pub fn run(&mut self, app: &mut impl App) -> Result<(), String> {
        let on_demand = self
            .0
            .run_on_demand_ext()
            .ok_or("the event loop can't run on demand here")?;
        on_demand
            .run_app_on_demand(&mut Handler(app))
            .map_err(|error| error.to_string())
    }
}

/// Wakes the event loop from any thread.
#[derive(Clone, Debug)]
pub struct EventLoopProxy(WinitProxy);

impl EventLoopProxy {
    pub fn wake_up(&self) {
        self.0.wake_up();
    }
}

/// The running event loop, handed to an [`App`] with every event.
#[repr(transparent)]
pub struct ActiveEventLoop(dyn WinitActiveEventLoop);

impl ActiveEventLoop {
    fn new(event_loop: &dyn WinitActiveEventLoop) -> &Self {
        // SAFETY: `ActiveEventLoop` is a transparent wrapper of the same
        // unsized type, so the reference keeps its layout and metadata.
        unsafe { &*(event_loop as *const dyn WinitActiveEventLoop as *const Self) }
    }

    pub fn create_window(&self, attributes: WindowAttributes) -> Result<Window, String> {
        self.0
            .create_window(attributes::winit_attributes(attributes))
            .map(|window| Window(window.into()))
            .map_err(|error| error.to_string())
    }

    pub fn create_proxy(&self) -> EventLoopProxy {
        EventLoopProxy(self.0.create_proxy())
    }

    /// The connection to the display the loop runs on.
    pub fn display(&self) -> impl HasDisplayHandle + use<> {
        self.0.owned_display_handle()
    }

    pub fn exit(&self) {
        self.0.exit();
    }

    pub fn monitors(&self) -> Vec<Monitor> {
        self.0
            .available_monitors()
            .map(|handle| monitor::monitor(&handle))
            .collect()
    }

    pub fn primary_monitor(&self) -> Option<Monitor> {
        self.0.primary_monitor().as_ref().map(monitor::monitor)
    }

    /// A pointer picture from straight RGBA pixels, with the pointer's tip
    /// at the hotspot.
    pub fn create_custom_cursor(
        &self,
        rgba: Vec<u8>,
        width: u16,
        height: u16,
        hotspot: (u16, u16),
    ) -> Result<CustomCursor, String> {
        let source = ::winit::cursor::CustomCursorSource::from_rgba(
            rgba, width, height, hotspot.0, hotspot.1,
        )
        .map_err(|error| error.to_string())?;
        self.0
            .create_custom_cursor(source)
            .map(CustomCursor)
            .map_err(|error| error.to_string())
    }

    /// Asks for the content of a drag over a window, which arrives as a
    /// [`WindowEvent::DragData`](crate::shell::WindowEvent::DragData).
    /// Returns false when the drag doesn't carry that kind.
    pub fn fetch_drag(&self, id: DragId, kind: DragKind) -> bool {
        let id = dnd::transfer_id(id);
        let hint = dnd::hint(kind);
        self.0
            .data_transfer(id)
            .is_ok_and(|transfer| transfer.has_type(&hint))
            && self.0.fetch_data_transfer(id, &hint).is_ok()
    }

    /// Tells the desktop which drops the window would accept now.
    pub fn set_drag_actions(&self, id: DragId, actions: &[DndAction]) {
        let actions = actions
            .iter()
            .copied()
            .map(convert::winit_dnd_action)
            .collect::<Vec<_>>();
        let _ = self.0.set_valid_dnd_actions(dnd::transfer_id(id), &actions);
    }

    pub fn start_drag(
        &self,
        window: &Window,
        drag: OutgoingDrag,
        actions: &[DndAction],
        icon: Option<DragIcon>,
    ) -> Result<DragId, String> {
        let actions = actions
            .iter()
            .copied()
            .map(convert::winit_dnd_action)
            .collect::<Vec<_>>();
        let icon = icon.and_then(|icon| {
            let picture = ::winit::icon::RgbaIcon::new(icon.rgba, icon.width, icon.height).ok()?;
            Some(::winit::event_loop::DragIcon {
                icon: picture.into(),
                offset_x: icon.offset_x,
                offset_y: icon.offset_y,
            })
        });
        self.0
            .start_drag(window.0.id(), dnd::transfer(drag), &actions, icon)
            .map(dnd::drag_id)
            .map_err(|error| error.to_string())
    }
}

struct Handler<'a, A: App>(&'a mut A);

impl<A: App> ApplicationHandler for Handler<'_, A> {
    fn can_create_surfaces(&mut self, event_loop: &dyn WinitActiveEventLoop) {
        self.0.resumed(ActiveEventLoop::new(event_loop));
    }

    fn destroy_surfaces(&mut self, event_loop: &dyn WinitActiveEventLoop) {
        self.0.suspended(ActiveEventLoop::new(event_loop));
    }

    fn proxy_wake_up(&mut self, event_loop: &dyn WinitActiveEventLoop) {
        self.0.woken(ActiveEventLoop::new(event_loop));
    }

    fn window_event(
        &mut self,
        event_loop: &dyn WinitActiveEventLoop,
        id: ::winit::window::WindowId,
        event: ::winit::event::WindowEvent,
    ) {
        if let Some(event) = convert::window_event(event) {
            self.0.window_event(
                ActiveEventLoop::new(event_loop),
                convert::window_id(id),
                event,
            );
        }
    }

    fn device_event(
        &mut self,
        event_loop: &dyn WinitActiveEventLoop,
        _device_id: Option<::winit::event::DeviceId>,
        event: ::winit::event::DeviceEvent,
    ) {
        if let ::winit::event::DeviceEvent::PointerMotion { delta } = event {
            self.0.device_event(
                ActiveEventLoop::new(event_loop),
                DeviceEvent::PointerMotion { delta },
            );
        }
    }

    fn about_to_wait(&mut self, event_loop: &dyn WinitActiveEventLoop) {
        let wake = self.0.about_to_wait(ActiveEventLoop::new(event_loop));
        if !event_loop.exiting() {
            event_loop.set_control_flow(wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
        }
    }
}
