//! Telling people the app failed, in a process of its own so the window
//! shows even when the failure took the app's own windows with it.

use std::process::Stdio;

use sabine_runtime::background_command;

use super::{emergency, icons};

pub(crate) const FAILURE_ARG: &str = "--sabine-failure";
pub(crate) const REOPEN_ARG: &str = "--sabine-reopen";

/// The failure process's exit code when people chose to open the app again.
const REOPEN_CODE: i32 = 10;

/// Whether a failure offers to open the app again.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reopen {
    Offer,
    Never,
}

impl Reopen {
    fn arg(self) -> &'static str {
        match self {
            Self::Offer => "reopen",
            Self::Never => "",
        }
    }
}

/// Logs `error` and shows it, and opens the app again, with the arguments it
/// started with, once this process has exited, when people choose to.
pub(crate) fn show_failure(title: &str, error: &dyn std::fmt::Display, reopen: Reopen) {
    sabine_runtime::report_error("startup", error);
    let message = error.to_string();
    let Ok(executable) = std::env::current_exe() else {
        emergency::show(title, &message);
        return;
    };
    let status = background_command(&executable)
        .args([FAILURE_ARG, title, &message, reopen.arg()])
        .status();
    match status.map(|status| status.code()) {
        Ok(Some(REOPEN_CODE)) => {
            let _ = background_command(executable)
                .arg(REOPEN_ARG)
                .arg(std::process::id().to_string())
                .args(std::env::args_os().skip(1))
                .stdin(Stdio::null())
                .spawn();
        }
        Ok(Some(0)) => {}
        _ => emergency::show(title, &message),
    }
}

/// Runs as the failure process, from the arguments after [`FAILURE_ARG`].
pub(super) fn show(args: &[String]) -> ! {
    let [title, message, reopen, ..] = args else {
        std::process::exit(1);
    };
    let failure = sabine_dialog::Failure {
        title,
        error: message,
        icon: icons::sabine,
        reopen: reopen == Reopen::Offer.arg(),
    };
    match sabine_dialog::show_failure(failure) {
        Ok(true) => std::process::exit(REOPEN_CODE),
        Ok(false) => std::process::exit(0),
        Err(error) => {
            sabine_runtime::report_error("startup", error);
            std::process::exit(1);
        }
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
