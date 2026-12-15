use dpi::{LogicalSize, PhysicalPosition, PhysicalSize};

/// A display as the windowing system describes it at the moment it was
/// asked.
#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    /// The platform's handle for it: the `CGDirectDisplayID` on macOS and
    /// the `HMONITOR` on Windows.
    pub native_id: u64,
    pub name: Option<String>,
    pub position: Option<PhysicalPosition<i32>>,
    pub size: Option<PhysicalSize<u32>>,
    pub refresh_rate_millihertz: Option<u32>,
    pub scale_factor: f64,
    /// Its size in the compositor's logical pixels, which Wayland tells
    /// apart from its size divided by its scale.
    pub logical_size: Option<LogicalSize<u32>>,
}

impl Monitor {
    pub fn logical_size(&self) -> Option<LogicalSize<u32>> {
        self.logical_size.or_else(|| {
            let scale = self.scale_factor.max(1.0);
            Some(self.size?.to_logical(scale))
        })
    }
}
