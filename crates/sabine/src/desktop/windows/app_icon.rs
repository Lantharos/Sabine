// ☢️ WARNING: RADIOACTIVE WINDOWS SLOP BELOW ☢️
//
// Bundling writes the app's icon into its executable as MAINICON. Windows
// gives a window no icon of its own, so the title bar, taskbar and Alt+Tab
// show it only once the window is handed one at the sizes the system uses.

use sabine_platform::shell::{WindowAttributes, WindowIcon};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXICON, SM_CXSMICON, SYSTEM_METRICS_INDEX,
};

const RESOURCE: &str = "MAINICON";

/// Gives a window the app's icon.
pub(crate) fn add_app_icon(attributes: &mut WindowAttributes) {
    attributes.icon = load(SM_CXSMICON);
    attributes.taskbar_icon = load(SM_CXICON);
}

fn load(metric: SYSTEM_METRICS_INDEX) -> Option<WindowIcon> {
    let size = u32::try_from(unsafe { GetSystemMetrics(metric) }).ok()?;
    Some(WindowIcon::Resource {
        name: RESOURCE.to_string(),
        size,
    })
}
