use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use sabine_bridge::BridgeRuntime;
use thermal_commands::CommandHandlers;

use super::{OSR_HOST_ARG, require_app_id};
use crate::bridge::{
    BridgeEventEmitter, BridgeWriter, HostWindowRegistry,
    frame::{Frame, HOST_OPEN_PREFIX},
    prepare_bridge_command, spawn_host_reader,
};
use crate::host::{
    ManagedChild, PrimaryWindow, ProcessCommand, SabineProcessHandle, SharedWindowHost, WindowId,
    spawn_child,
};
use crate::launch::metrics::LaunchMetrics;
use crate::window::config::SabineWindowConfig;
use crate::{SabineError, SabineProcess, SabineResult};

pub(crate) fn launch_process(
    runtime_dir: &Path,
    config: &SabineWindowConfig,
    bridge_handlers: &CommandHandlers,
    url: &str,
    (handle, command_receiver): (
        SabineProcessHandle,
        crossbeam_channel::Receiver<ProcessCommand>,
    ),
    bridge_emitter: BridgeEventEmitter,
    metrics: LaunchMetrics,
) -> SabineResult<SabineProcess> {
    let app_id = require_app_id(config)?;
    let runtime_lease = sabine_runtime::RuntimeLease::acquire(runtime_dir).map_err(|error| {
        SabineError::CreationFailed {
            message: format!("failed to lease Sabine runtime: {error}"),
        }
    })?;
    let host_binary = crate::host::app_host(config, runtime_dir)
        .map_err(|message| SabineError::CreationFailed { message })?;
    #[cfg(target_os = "linux")]
    let installation = crate::host::Installation::hold(config);
    #[cfg(target_os = "linux")]
    let confinement = crate::launch::confine::apply(config, runtime_dir, &host_binary)?;
    metrics.mark("host.ready");
    let (window_closed_sender, window_closed_receiver) = crossbeam_channel::unbounded();
    let (child_exit_sender, child_exit_receiver) = crossbeam_channel::unbounded();
    let mut process = SabineProcess {
        _runtime_lease: runtime_lease,
        host: None,
        next_window_id: 1,
        primary: None,
        primary_status: None,
        background: config.background,
        extra_windows: Vec::new(),
        pending_windows: Vec::new(),
        window_closed_sender,
        window_closed_receiver,
        child_exit_sender,
        child_exit_receiver,
        command_receiver,
        handle,
        quitting: false,
        bridge_threads: Vec::new(),
        bridge_emitter,
        desktop_services: None,
        open_urls: config.listeners.open_urls.clone(),
        desktop_event_thread: None,
        desktop_event_stop: None,
        activity: sabine_bridge::ActivityRegistry::keeping_awake(crate::desktop::keep_awake),
        idle: crate::desktop::IdleWatches::default(),
        metrics,
        windows: WindowContext {
            runtime_dir: runtime_dir.to_path_buf(),
            host_binary,
            bridge_handlers: bridge_handlers.clone(),
            primary: config.clone(),
            url: url.to_string(),
            restoring: restoring_window(app_id),
        },
        #[cfg(target_os = "linux")]
        installation,
        #[cfg(target_os = "linux")]
        closing_windows: Vec::new(),
        #[cfg(target_os = "linux")]
        confinement,
    };
    if !config.app_menu.is_empty() {
        process.bridge_emitter.set_app_menu(&config.app_menu);
    }
    if !config.background {
        open_primary_window(&mut process, launch_activation_token())?;
        if let Some(host) = &process.host {
            process
                .metrics
                .mark(format!("osr_host.spawned.pid.{}", host.child.id()));
        }
    }
    Ok(process)
}

#[cfg(target_os = "linux")]
fn restoring_window(app_id: &str) -> Option<String> {
    crate::window::restore::launched(app_id)
}

#[cfg(not(target_os = "linux"))]
fn restoring_window(_app_id: &str) -> Option<String> {
    None
}

#[cfg(target_os = "linux")]
fn launch_activation_token() -> Option<String> {
    crate::desktop::startup_activation_token()
}

#[cfg(not(target_os = "linux"))]
fn launch_activation_token() -> Option<String> {
    None
}

pub(crate) struct WindowContext {
    pub(crate) runtime_dir: PathBuf,
    pub(crate) host_binary: PathBuf,
    pub(crate) bridge_handlers: CommandHandlers,
    pub(crate) primary: SabineWindowConfig,
    pub(crate) url: String,
    /// The key of the window the desktop asked the first window to open as
    /// again, until that window opens.
    pub(crate) restoring: Option<String>,
}

/// Opens the window the app launches with, again after it closed when the app
/// runs in the background.
pub(crate) fn open_primary_window(
    process: &mut SabineProcess,
    activation_token: Option<String>,
) -> SabineResult<()> {
    let config = process.windows.primary.clone();
    let url = process.windows.url.clone();
    let restoring = process.windows.restoring.take();
    let handlers = process.windows.bridge_handlers.clone();
    let (id, ready) = open_window_in_host(
        process,
        &config,
        handlers,
        &url,
        activation_token,
        restoring,
    )?;
    process.primary = Some(PrimaryWindow {
        id,
        ready,
        is_ready: false,
    });
    Ok(())
}

/// Opens another window with the first window's app id and commands, and the
/// commands of its own, which answer in place of the first window's for a
/// command both register.
pub(crate) fn attach_open_window(
    process: &mut SabineProcess,
    config: &SabineWindowConfig,
    own_handlers: CommandHandlers,
    url: &str,
) -> SabineResult<WindowId> {
    let mut window_config = config.clone();
    window_config.app_id = process.windows.primary.app_id.clone();
    for descriptor in process.windows.primary.bridge.descriptors() {
        window_config.bridge.register_descriptor(descriptor.clone());
    }
    window_config.listeners.open_urls = process.open_urls.clone();
    window_config.logging = process.windows.primary.logging.clone();
    window_config.listeners.desktop_events =
        process.windows.primary.listeners.desktop_events.clone();
    let mut handlers = process.windows.bridge_handlers.clone();
    handlers.extend(own_handlers);
    let (window_id, _) = open_window_in_host(process, &window_config, handlers, url, None, None)?;
    process.extra_windows.push(window_id);
    Ok(window_id)
}

fn open_window_in_host(
    process: &mut SabineProcess,
    config: &SabineWindowConfig,
    handlers: CommandHandlers,
    url: &str,
    activation_token: Option<String>,
    restoring: Option<String>,
) -> SabineResult<(WindowId, crossbeam_channel::Receiver<()>)> {
    if let Some(host) = &mut process.host
        && !matches!(host.child.try_wait(), Ok(None))
    {
        process.host = None;
    }

    let window_id = process.allocate_window_id();
    let config_json = window_config_json(
        &process.windows.runtime_dir,
        &process.windows.host_binary,
        config,
        url,
        activation_token,
        restoring,
    )?;
    let open_line = format!("{HOST_OPEN_PREFIX}{window_id}\t{config_json}");

    if let Some(host) = &process.host {
        let ready = host.registry.register(
            window_id,
            BridgeRuntime::new(handlers.clone()),
            &process.activity,
            &process.idle,
            &process.bridge_emitter,
            host.writer.clone(),
            config.listeners.clone(),
        );
        if !host.writer.send(Frame::shared(&open_line, None)) {
            host.registry.unregister(
                window_id,
                &process.activity,
                &process.idle,
                &process.bridge_emitter,
            );
            process.host = None;
        } else {
            process
                .bridge_emitter
                .attach(window_id, host.writer.clone(), &process.activity);
            return Ok((window_id, ready));
        }
    }

    #[cfg(target_os = "linux")]
    let (mut child, surfaces) =
        spawn_osr_host_child(config, &open_line, process.confinement.as_ref())?;
    #[cfg(not(target_os = "linux"))]
    let mut child = spawn_osr_host_child(config, &open_line)?;
    #[cfg(target_os = "windows")]
    let host_pid = child.id();
    let writer = BridgeWriter::spawn(
        child
            .stdin
            .take()
            .expect("the window host's input is piped"),
        #[cfg(target_os = "windows")]
        host_pid,
    );
    let stdout = child
        .stdout
        .take()
        .expect("the window host's output is piped");
    let registry = HostWindowRegistry::default();
    let ready = registry.register(
        window_id,
        BridgeRuntime::new(handlers),
        &process.activity,
        &process.idle,
        &process.bridge_emitter,
        writer.clone(),
        config.listeners.clone(),
    );
    process
        .bridge_emitter
        .attach(window_id, writer.clone(), &process.activity);
    let reader = spawn_host_reader(
        stdout,
        registry.clone(),
        process.activity.clone(),
        process.idle.clone(),
        process.bridge_emitter.clone(),
        process.handle.clone(),
        process.window_closed_sender.clone(),
        process.child_exit_sender.clone(),
    );
    process
        .bridge_threads
        .retain(|thread| !thread.is_finished());
    process.bridge_threads.push(reader);
    let child = ManagedChild::new(child, process.child_exit_sender.clone()).map_err(|error| {
        SabineError::CreationFailed {
            message: format!("failed to own OSR process: {error}"),
        }
    })?;
    process.host = Some(SharedWindowHost {
        child,
        writer,
        registry,
        #[cfg(target_os = "linux")]
        surfaces,
    });
    Ok((window_id, ready))
}

/// Only a window someone asked for carries an activation token: the one the
/// launch opens, or the one an activation opens for a background app. Only
/// the window the launch opens may open as a window the desktop restores.
fn window_config_json(
    runtime_dir: &Path,
    host_binary: &Path,
    config: &SabineWindowConfig,
    url: &str,
    activation_token: Option<String>,
    restoring: Option<String>,
) -> SabineResult<String> {
    let _app_id = require_app_id(config)?;
    let mut body = serde_json::json!({
        "runtime_dir": runtime_dir,
        "host_binary": host_binary,
        "url": url,
        "web_root": config.web_root()?,
        "local_files": config.local_files,
        "app_id": config.app_id,
        "title": config.title,
        "width": config.width,
        "height": config.height,
        "min_width": config.min_width,
        "min_height": config.min_height,
        "max_size": config.max_size,
        "maximized": config.maximized,
        "remember_size": config.remember_size,
        "resizable": config.resizable,
        "visible": config.visible,
        "active": config.active,
        "hide_on_blur": config.hide_on_blur,
        "hide_on_close": config.hide_on_close,
        "asks_before_closing": config.listeners.close_request.is_some(),
        "asks_permissions": config.listeners.permission.is_some(),
        "skip_taskbar": config.skip_taskbar,
        "always_on_top": config.always_on_top,
        "overlay": config.overlay,
        "transparent": config.transparent,
        "background_color": {
            "light": config.background_color.light.to_rgba8(),
            "dark": config.background_color.dark.to_rgba8(),
        },
        "splash_delay_ms": config.splash.map(|delay| delay.as_millis() as u64),
        "background_effect": config.background_effect.as_str(),
        "backdrop_role": config.backdrop.role.as_str(),
        "backdrop_preference": config.backdrop.preference.as_str(),
        "chrome": config.chrome.as_str(),
        "titlebar_overlay": config.titlebar_overlay,
        "bridge_policy": bridge_policy(config, url),
        "regions": crate::osr::protocol::regions_to_json(&config.regions),
        "drag_regions": crate::osr::protocol::rects_to_json(&config.drag_regions),
        "drag_exclusion_regions": crate::osr::protocol::rects_to_json(&config.drag_exclusion_regions),
        "control_regions": crate::osr::protocol::control_regions_to_json(&config.control_regions),
        "lifecycle": crate::osr::protocol::lifecycle_to_json(&config.lifecycle),
        "dev_mode": config.dev_mode(),
        "remote_devtools_port": config.effective_remote_devtools_port(),
        "crash_upload_url": if config.dev_mode() { None } else { config.crash_upload_url.as_deref() },
    });
    body["screen_share"] = serde_json::json!(config.screen_share);
    #[cfg(target_os = "linux")]
    {
        body["vaapi_hardware_decode"] = config.browser.vaapi_hardware_decode.into();
        body["activation_token"] = activation_token.into();
        body["shared_runtime"] = config.shares_runtime().into();
        body["password_store"] = config.password_store().as_str().into();
        body["parent_window"] = config.parent_window.clone().into();
        body["modal"] = config.modal.into();
        body["desktop_entry"] = config.desktop_entry.clone().into();
        body["restoring"] = restoring.into();
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (activation_token, restoring);
    Ok(body.to_string())
}

#[cfg(target_os = "linux")]
fn spawn_osr_host_child(
    config: &SabineWindowConfig,
    initial_open_line: &str,
    confinement: Option<&crate::launch::confine::Confinement>,
) -> SabineResult<(std::process::Child, crate::surface::SurfaceClaims)> {
    let mut command = window_host_command()?;
    let (surfaces, host_end) =
        crate::surface::SurfaceClaims::pass_to(&mut command).map_err(|error| {
            SabineError::CreationFailed {
                message: format!("failed to connect native surfaces: {error}"),
            }
        })?;
    let child = start_osr_host_child(command, config, initial_open_line, confinement)?;
    drop(host_end);
    Ok((child, surfaces))
}

#[cfg(not(target_os = "linux"))]
fn spawn_osr_host_child(
    config: &SabineWindowConfig,
    initial_open_line: &str,
) -> SabineResult<std::process::Child> {
    start_osr_host_child(window_host_command()?, config, initial_open_line)
}

fn start_osr_host_child(
    mut command: Command,
    config: &SabineWindowConfig,
    initial_open_line: &str,
    #[cfg(target_os = "linux")] confinement: Option<&crate::launch::confine::Confinement>,
) -> SabineResult<std::process::Child> {
    let app_id = require_app_id(config)?;
    #[cfg(not(target_os = "linux"))]
    let _ = app_id;
    sabine_runtime::configure_background_command(&mut command);
    command
        .arg(OSR_HOST_ARG)
        .env_remove("XDG_ACTIVATION_TOKEN")
        .env_remove("DESKTOP_STARTUP_ID")
        .stderr(Stdio::piped());
    #[cfg(target_os = "linux")]
    {
        command
            .env_remove(crate::window::restore::RESTORE_WINDOWS)
            .envs(crate::launch::sound::app_environment(
                app_id,
                config.app_name.as_deref().unwrap_or(app_id),
                config.sound_role,
            ));
        if let Some(confinement) = confinement {
            confinement.apply_env(&mut command);
        }
    }
    prepare_bridge_command(&mut command);
    let mut child = spawn_child(command).map_err(|error| SabineError::CreationFailed {
        message: format!("failed to launch Sabine OSR host: {error}"),
    })?;
    sabine_runtime::capture_diagnostics(&mut child, "osr");
    Frame::write_for_window(
        child
            .stdin
            .as_mut()
            .expect("the window host's input is piped"),
        crate::bridge::frame::ALL_WINDOWS,
        initial_open_line,
        None,
    )
    .map_err(|error| SabineError::CreationFailed {
        message: format!("failed to configure Sabine OSR host: {error}"),
    })?;
    Ok(child)
}

/// What the window's pages may do: which documents get the bridge, the commands they
/// call, the permissions they may ask for, and how their downloads and spellcheck go.
fn bridge_policy(config: &SabineWindowConfig, url: &str) -> serde_json::Value {
    serde_json::json!({
        "enabled": true,
        "documentPrefix": if url.starts_with(crate::launch::APP_URL_PREFIX) { crate::launch::APP_URL_PREFIX } else { "" },
        "origins": if config.security.remote_content { config.security.allowed_origins.clone() } else { Vec::new() },
        "commandOrigins": config.bridge.descriptors().iter()
            .filter(|descriptor| !descriptor.allowed_origins.is_empty())
            .map(|descriptor| (descriptor.name.clone(), serde_json::json!(descriptor.allowed_origins)))
            .collect::<serde_json::Map<String, serde_json::Value>>(),
        "commands": sabine_bridge::page_commands(config.bridge.commands(), config.native_media(), config.native_surfaces()),
        "bytes": true,
        "consoleLog": config.logs_page_console(),
        "permissions": config.permission_names(),
        "downloads": {
            "decide": config.listeners.downloads.decide.is_some(),
            "report": config.listeners.downloads.listens(),
        },
        "spellcheck": config.spellcheck.to_json(),
    })
}

/// The app's own program as a window host. On Linux it runs from the file
/// this process runs, which stays the same program when an update replaced
/// the app's files meanwhile.
#[cfg(target_os = "linux")]
fn window_host_command() -> SabineResult<Command> {
    use std::os::unix::process::CommandExt;
    let mut command = Command::new("/proc/self/exe");
    if let Ok(program) = std::env::current_exe() {
        command.arg0(program);
    }
    Ok(command)
}

#[cfg(not(target_os = "linux"))]
fn window_host_command() -> SabineResult<Command> {
    std::env::current_exe()
        .map(Command::new)
        .map_err(|error| SabineError::CreationFailed {
            message: error.to_string(),
        })
}
