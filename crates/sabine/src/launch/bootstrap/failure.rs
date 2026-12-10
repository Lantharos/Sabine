//! Telling people the app failed, in a process of its own so the window
//! shows even when the failure took the app's own windows with it.

use sabine_runtime::background_command;

use super::emergency;

/// Logs `error` and shows it through `sabine-service`.
pub(crate) fn show_failure(title: &str, error: &dyn std::fmt::Display) {
    sabine_runtime::report_error("startup", error);
    let message = error.to_string();
    let shown = sabine_service::resolve_service_executable()
        .ok()
        .is_some_and(|service| {
            background_command(service)
                .args(["dialog", "failure", "--", title, &message])
                .status()
                .is_ok_and(|status| status.success())
        });
    if !shown {
        emergency::show(title, &message);
    }
}
