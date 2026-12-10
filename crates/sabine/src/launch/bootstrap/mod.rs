mod emergency;
mod failure;
pub(crate) mod installer;
pub(crate) mod standalone;
mod standing;

use crate::launch::executable::launch_executable;
use crate::window::config::SabineWindowConfig;
use crate::{SabineError, SabineResult};
use sabine_runtime::{
    RuntimeConfig, RuntimeInfo, background_command, configure_background_command, resolve_runtime,
};
use sabine_service::{AppManifest, SabineService};
use serde::Serialize;
use std::{
    ffi::OsString,
    io::Write,
    process::{Command, Stdio},
};

pub(crate) use failure::{REOPEN_ARG, Reopen, show_failure};

/// Runs the mode Sabine started this process in, whose arguments Sabine
/// wrote itself.
pub(crate) fn run_from_args(raw_args: &[OsString]) -> bool {
    if raw_args
        .iter()
        .any(|arg| arg == crate::updates::APPLY_UPDATE_ARG)
    {
        crate::updates::apply_standalone_update(raw_args);
    }
    if let Some(index) = raw_args.iter().position(|arg| arg == REOPEN_ARG) {
        failure::reopen(&raw_args[index + 1..]);
    }
    false
}

/// Makes sure this machine has the Sabine service and a runtime, registering
/// the app, and returns the runtime to launch with.
pub(crate) fn prepare(config: &SabineWindowConfig) -> SabineResult<RuntimeInfo> {
    if config.standalone() {
        return standalone::prepare(config);
    }
    let register = app_manifest(config);
    let runtime = match resolve_runtime(&config.runtime) {
        Ok(runtime) => {
            adopt(config, &runtime, register)?;
            runtime
        }
        Err(_) => {
            run_bootstrap_install(config, register)?;
            resolve_runtime(&config.runtime)?
        }
    };
    relaunch_managed_update(config);
    standing::check_store_standing(config);
    Ok(runtime)
}

fn adopt(
    config: &SabineWindowConfig,
    runtime: &RuntimeInfo,
    register: Option<AppManifest>,
) -> SabineResult<()> {
    let report = match sabine_service::adopt(runtime, register) {
        Ok(report) => report,
        Err(error @ sabine_service::ServiceError::IncompatibleApp(_)) => {
            relaunch_managed_update(config);
            let message = error.to_string();
            return Err(SabineError::CreationFailed { message });
        }
        Err(error) => {
            return Err(SabineError::CreationFailed {
                message: format!("failed to register with Sabine service: {error}"),
            });
        }
    };
    if crate::launch::metrics::trace_enabled() {
        eprintln!(
            "sabine-service ready runtime={} daemon={} login_autostart={}",
            report.runtime_version, report.daemon_running, report.login_autostart
        );
    }
    Ok(())
}

fn relaunch_managed_update(config: &SabineWindowConfig) {
    if config.dev_mode() {
        return;
    }
    let Some(id) = config.app_id.as_deref() else {
        return;
    };
    let Ok(registered) = SabineService::default().app(id) else {
        return;
    };
    let Ok(current) = launch_executable() else {
        return;
    };
    let desired = registered.manifest.executable;
    let current = current.canonicalize().unwrap_or(current);
    let desired = desired.canonicalize().unwrap_or(desired);
    if current == desired || !desired.is_file() {
        return;
    }
    let mut command = background_command(desired);
    let launched = command
        .args(std::env::args_os().skip(1))
        .stdin(Stdio::null())
        .spawn()
        .is_ok();
    if launched {
        std::process::exit(0);
    }
}

fn run_bootstrap_install(
    config: &SabineWindowConfig,
    register: Option<AppManifest>,
) -> SabineResult<()> {
    let service = sabine_service::resolve_service_executable()
        .or_else(|_| sabine_service::ensure_service_executable(|_| {}))
        .map_err(|error| SabineError::CreationFailed {
            message: format!("failed to prepare Sabine service: {error}"),
        })?;
    let request = serde_json::to_vec(&BootstrapRequest {
        runtime: config.runtime.clone(),
        register,
    })
    .map_err(|error| SabineError::CreationFailed {
        message: format!("failed to prepare Sabine bootstrap: {error}"),
    })?;
    let mut command = Command::new(service);
    configure_background_command(&mut command);
    let mut setup = command
        .args(["dialog", "bootstrap"])
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|error| SabineError::CreationFailed {
            message: format!("failed to launch Sabine bootstrap: {error}"),
        })?;
    let handed = setup
        .stdin
        .take()
        .expect("the setup's input is piped")
        .write_all(&request);
    let status = setup.wait().map_err(|error| SabineError::CreationFailed {
        message: format!("Sabine setup did not finish: {error}"),
    })?;
    handed.map_err(|error| SabineError::CreationFailed {
        message: format!("failed to hand Sabine setup its request: {error}"),
    })?;
    match status.code() {
        Some(0) => Ok(()),
        Some(2) => Err(SabineError::SetupCancelled),
        Some(3) => Err(SabineError::SetupFailed),
        _ => Err(SabineError::CreationFailed {
            message: format!(
                "Sabine setup stopped unexpectedly ({status}); details: {}",
                sabine_runtime::diagnostic_path("setup").display()
            ),
        }),
    }
}

pub(crate) fn app_manifest(config: &SabineWindowConfig) -> Option<AppManifest> {
    let id = config.app_id.as_ref()?;
    let executable = launch_executable().ok()?;
    Some(AppManifest {
        id: id.clone(),
        name: config.title.clone(),
        version: config
            .app_version
            .clone()
            .unwrap_or_else(|| "0.0.0".to_string()),
        executable,
        args: Vec::new(),
        update: config.app_update.clone(),
        sabine: sabine_service::SabineVersion::app_interface(),
    })
}

/// What the setup process prepares, handed to it on its input.
#[derive(Serialize)]
struct BootstrapRequest {
    runtime: RuntimeConfig,
    register: Option<AppManifest>,
}
