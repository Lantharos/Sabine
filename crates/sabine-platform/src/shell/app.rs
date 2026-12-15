use super::{ActiveEventLoop, DeviceEvent, WindowEvent, WindowId};

/// What runs on an event loop: it opens windows once the loop can show
/// them and hears everything that happens to them.
pub trait App {
    /// Windows can be created, at start and again after the display came
    /// back.
    fn resumed(&mut self, event_loop: &ActiveEventLoop);

    /// The display went away, along with every window on it.
    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {}

    /// An [`EventLoopProxy`](super::EventLoopProxy) woke the loop.
    fn woken(&mut self, _event_loop: &ActiveEventLoop) {}

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent);

    fn device_event(&mut self, _event_loop: &ActiveEventLoop, _event: DeviceEvent) {}

    /// The loop is about to sleep. Returns when to wake it again, if
    /// nothing else does before.
    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) -> Option<std::time::Instant> {
        None
    }
}
