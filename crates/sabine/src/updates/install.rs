use std::{io, path::PathBuf, process::Stdio};

use sabine_runtime::background_command;
use sabine_service::AppUpdater;

use crate::launch::bootstrap::{Reopen, show_failure};
use crate::launch::executable::launch_executable;

pub(crate) const APPLY_UPDATE_ARG: &str = "--sabine-apply-update";

/// Starts the program that installs the downloaded update once this process
/// has ended, and starts the app again.
pub(super) fn start_installer(updater: &AppUpdater) -> io::Result<()> {
    let target = launch_executable()?;
    let pid = std::process::id().to_string();
    let mut command = match updater {
        AppUpdater::Shared { id, .. } => {
            let service = sabine_service::resolve_service_executable()
                .map_err(|error| io::Error::other(error.to_string()))?;
            let mut command = background_command(service);
            command
                .args(["apply-update", id, "--wait-pid", &pid, "--relaunch"])
                .arg(target);
            command
        }
        AppUpdater::Standalone(updates) => {
            let mut command = background_command(helper_executable(updates.id())?);
            command
                .arg(APPLY_UPDATE_ARG)
                .arg(updates.pending_path())
                .arg(pid)
                .arg(target);
            command
        }
    };
    command.stdin(Stdio::null()).spawn().map(drop)
}

/// The program that installs a standalone app's update once the app has
/// quit. Outside macOS it runs from a copy, since Windows can't replace a
/// program that is running and an AppImage's files go away with the app.
fn helper_executable(id: &str) -> io::Result<PathBuf> {
    let executable = std::env::current_exe()?;
    if cfg!(target_os = "macos") {
        return Ok(executable);
    }
    let dir = sabine_runtime::sabine_data_dir()
        .join("updates")
        .join("helpers");
    std::fs::create_dir_all(&dir)?;
    let suffix = sabine_runtime::random_hex(6)?;
    let helper = dir.join(format!(
        "{id}-update-{suffix}{}",
        std::env::consts::EXE_SUFFIX
    ));
    std::fs::copy(&executable, &helper)?;
    Ok(helper)
}

/// Runs as the helper: waits for the app to quit, installs its update and
/// starts it again, the new version or, when installing failed, the old one.
pub(crate) fn apply_standalone_update(args: &[std::ffi::OsString]) -> ! {
    let index = args
        .iter()
        .position(|arg| arg == APPLY_UPDATE_ARG)
        .expect("the helper runs with its argument");
    let [pending, pid, target] = &args[index + 1..] else {
        show_failure(
            "The update couldn't be installed",
            &"the update helper was started without its arguments",
            Reopen::Never,
        );
        std::process::exit(1);
    };
    if let Some(pid) = pid.to_str().and_then(|pid| pid.parse().ok()) {
        sabine_runtime::wait_for_exit(pid);
    }
    if let Err(error) = sabine_service::apply_standalone_update(pending.as_ref(), target.as_ref()) {
        show_failure("The update couldn't be installed", &error, Reopen::Never);
    }
    if let Err(error) = background_command(target).stdin(Stdio::null()).spawn() {
        show_failure("The app couldn't start again", &error, Reopen::Never);
    }
    std::process::exit(0);
}
