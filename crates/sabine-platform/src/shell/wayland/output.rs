use dpi::{LogicalPosition, LogicalSize, PhysicalSize};
use smithay_client_toolkit::output::OutputData;
use wayland_client::Proxy;
use wayland_client::protocol::wl_output::WlOutput;

use crate::shell::Monitor;

pub(super) fn monitor(output: &WlOutput) -> Option<Monitor> {
    let data = output.data::<OutputData>()?;
    Some(data.with_output_info(|info| {
        let scale = f64::from(info.scale_factor);
        let mode = info.modes.iter().find(|mode| mode.current);
        let origin = info.logical_position.unwrap_or(info.location);
        Monitor {
            native_id: u64::from(info.id),
            name: info.name.clone(),
            position: Some(LogicalPosition::<i32>::from(origin).to_physical(scale)),
            size: mode.and_then(|mode| {
                let (width, height) = mode.dimensions;
                Some(PhysicalSize::new(
                    width.try_into().ok()?,
                    height.try_into().ok()?,
                ))
            }),
            refresh_rate_millihertz: mode.and_then(|mode| mode.refresh_rate.try_into().ok()),
            scale_factor: scale,
            logical_size: info.logical_size.and_then(|(width, height)| {
                Some(LogicalSize::new(
                    width.try_into().ok()?,
                    height.try_into().ok()?,
                ))
            }),
        }
    }))
}
