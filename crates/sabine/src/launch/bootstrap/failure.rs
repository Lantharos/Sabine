//! Telling people the app failed, in a process of its own so the window
//! shows even when the failure took the app's own windows with it.

use std::process::Stdio;

use sabine_runtime::background_command;

use super::emergency;

pub(crate) const REOPEN_ARG: &str = "--sabine-reopen";

/// The failure dialog's exit code when people chose to open the app again.
const REOPEN_CODE: i32 = 10;

/// Whether a failure offers to open the app again.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reopen {
    Offer,
    Never,
}

/// Logs `error` and shows it through `sabine-service`, opening the app again
/// with its original arguments once this process has exited when people choose
/// to.
pub(crate) fn show_failure(title: &str, error: &dyn std::fmt::Display, reopen: Reopen) {
    sabine_runtime::report_error("startup", error);
    let message = error.to_string();
    let Ok(service) = sabine_service::resolve_service_executable() else {
        emergency::show(title, &message);
        return;
    };
    let mut command = background_command(&service);
    command.args(["dialog", "failure"]);
    if reopen == Reopen::Offer {
        command.arg("--reopen");
    }
    command.args(["--", title, &message]);
    match command.status().map(|status| status.code()) {
        Ok(Some(REOPEN_CODE)) => {
            if let Ok(executable) = std::env::current_exe() {
                let _ = background_command(executable)
                    .arg(REOPEN_ARG)
                    .arg(std::process::id().to_string())
                    .args(std::env::args_os().skip(1))
                    .stdin(Stdio::null())
                    .spawn();
            }
        }
        Ok(Some(0)) => {}
        _ => emergency::show(title, &message),
    }
}

/// Runs as the reopen helper, from the arguments after [`REOPEN_ARG`]: waits
/// for the failed app to exit, so its single instance is free, then opens it
/// again.
pub(super) fn reopen(args: &[std::ffi::OsString]) -> ! {
    let Some((pid, app_args)) = args.split_first() else {
        std::process::exit(1);
    };
    if let Some(pid) = pid.to_str().and_then(|pid| pid.parse().ok()) {
        sabine_runtime::wait_for_exit(pid);
    }
    let opened = std::env::current_exe().and_then(|executable| {
        background_command(executable)
            .args(app_args)
            .stdin(Stdio::null())
            .spawn()
    });
    std::process::exit(i32::from(opened.is_err()));
}
