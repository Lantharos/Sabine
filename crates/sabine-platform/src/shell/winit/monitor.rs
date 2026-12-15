use ::winit::monitor::MonitorHandle;

use crate::shell::Monitor;

pub(super) fn monitor(handle: &MonitorHandle) -> Monitor {
    let mode = handle.current_video_mode();
    Monitor {
        native_id: handle.native_id(),
        name: handle.name().map(std::borrow::Cow::into_owned),
        position: handle.position(),
        size: mode.as_ref().map(|mode| mode.size()),
        refresh_rate_millihertz: mode
            .as_ref()
            .and_then(|mode| mode.refresh_rate_millihertz())
            .map(|rate| rate.get()),
        scale_factor: handle.scale_factor(),
        logical_size: logical_size(handle),
    }
}

#[cfg(target_os = "linux")]
fn logical_size(handle: &MonitorHandle) -> Option<dpi::LogicalSize<u32>> {
    use ::winit::platform::wayland::MonitorHandleExtWayland;
    handle.logical_size()
}

#[cfg(not(target_os = "linux"))]
fn logical_size(_handle: &MonitorHandle) -> Option<dpi::LogicalSize<u32>> {
    None
}
