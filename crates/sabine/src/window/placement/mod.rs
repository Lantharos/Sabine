//! Where a window opens: centered on the launch monitor, at the size it
//! last closed with or at a share of the screen.

pub(crate) mod remembered_size;

use winit::{
    dpi::{LogicalSize, PhysicalPosition},
    event_loop::ActiveEventLoop,
    monitor::MonitorHandle,
};

/// Where an overlay of `width` × `height` logical pixels goes on the launch
/// screen, at its placement.
#[cfg(not(target_os = "linux"))]
pub(crate) fn overlay_position(
    event_loop: &dyn ActiveEventLoop,
    overlay: crate::SabineOverlay,
    width: u32,
    height: u32,
) -> Option<PhysicalPosition<i32>> {
    let monitor = launch_monitor(event_loop)?;
    let screen = monitor.current_video_mode()?.size();
    let origin = monitor.position()?;
    let scale = monitor.scale_factor().max(1.0);
    let scaled = crate::SabineOverlay {
        margin: (f64::from(overlay.margin) * scale).round() as u32,
        ..overlay
    };
    let (x, y) = scaled.origin(
        (f64::from(origin.x), f64::from(origin.y)),
        (f64::from(screen.width), f64::from(screen.height)),
        (f64::from(width) * scale, f64::from(height) * scale),
    );
    Some(PhysicalPosition::new(x.round() as i32, y.round() as i32))
}

pub(crate) fn centered_window_position(
    event_loop: &dyn ActiveEventLoop,
    width: u32,
    height: u32,
) -> Option<PhysicalPosition<i32>> {
    let monitor = launch_monitor(event_loop)?;
    let mode = monitor.current_video_mode()?;
    let monitor_size = mode.size();
    let monitor_position = monitor.position()?;
    let scale = monitor.scale_factor().max(1.0);
    let physical_width = (f64::from(width) * scale).round() as i32;
    let physical_height = (f64::from(height) * scale).round() as i32;
    let x = monitor_position.x + (monitor_size.width as i32 - physical_width).max(0) / 2;
    let y = monitor_position.y + (monitor_size.height as i32 - physical_height).max(0) / 2;
    Some(PhysicalPosition::new(x, y))
}

/// The size of a window opening at `share` of the launch screen's width and
/// height, within `min` and `max`.
pub(crate) fn screen_share_size(
    event_loop: &dyn ActiveEventLoop,
    (width_share, height_share): (f64, f64),
    min: (u32, u32),
    max: Option<sabine_bridge::WindowSize>,
) -> Option<(u32, u32)> {
    let screen = logical_size(&launch_monitor(event_loop)?)?;
    let max = max.map_or((u32::MAX, u32::MAX), |size| (size.width, size.height));
    let fit = |length: u32, share: f64, min: u32, max: u32| {
        ((f64::from(length) * share).round() as u32).clamp(min, max.max(min))
    };
    Some((
        fit(screen.width, width_share, min.0, max.0),
        fit(screen.height, height_share, min.1, max.1),
    ))
}

#[cfg(target_os = "linux")]
fn logical_size(monitor: &MonitorHandle) -> Option<LogicalSize<u32>> {
    use winit::platform::wayland::MonitorHandleExtWayland;
    monitor.logical_size()
}

#[cfg(not(target_os = "linux"))]
fn logical_size(monitor: &MonitorHandle) -> Option<LogicalSize<u32>> {
    let scale = monitor.scale_factor().max(1.0);
    Some(monitor.current_video_mode()?.size().to_logical(scale))
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn launch_scale_factor(event_loop: &dyn ActiveEventLoop) -> f64 {
    launch_monitor(event_loop).map_or(1.0, |monitor| monitor.scale_factor().max(1.0))
}

fn launch_monitor(event_loop: &dyn ActiveEventLoop) -> Option<MonitorHandle> {
    event_loop
        .primary_monitor()
        .or_else(|| event_loop.available_monitors().next())
}
