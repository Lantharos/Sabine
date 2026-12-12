use std::{
    collections::HashMap,
    io::BufReader,
    process::{ChildStdout, Command, Stdio},
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
};

use thermal_desktop::{PlatformEvent, PowerEvent, PowerSource, SingleInstancePolicy};

use super::emitter::BridgeEventEmitter;
use super::frame::{Frame, WINDOW_CLOSED_PREFIX, WINDOW_FAILED_PREFIX};
use super::listeners::WindowReports;
use super::request_dispatch::{BridgeIpcRequest, BridgeRequestDispatcher, REQUEST_PREFIX};
use super::writer::BridgeWriter;
use super::{APP_MENU_LINE, DIALOG_ANSWER_LINE};
use crate::desktop::IdleWatches;
use crate::host::{SabineProcessHandle, WindowId};
use crate::launch::browser::HOST_CONTROL_PREFIX;
use crate::window::{DISPLAYS_LINE, PAGE_LOST_LINE, PAGE_STARTED_LINE, WindowListeners};

/// A window host writes this when people move focus to its window.
pub(crate) const FOCUSED_LINE: &str = "SABINE_WINDOW_FOCUSED";
/// A window host writes this once it is closing for good, so the app knows
/// it ends with its last such window.
#[cfg(target_os = "linux")]
pub(crate) const CLOSING_LINE: &str = "SABINE_WINDOW_CLOSING";
/// A window host writes this when someone chose to quit the app from its
/// menus.
pub(crate) const QUIT_REQUESTED_LINE: &str = "SABINE_QUIT_REQUESTED";

/// The event every page of the app hears, if any: a window's pages hear
/// about its notifications from the window itself.
pub(crate) fn platform_event_payload(
    event: PlatformEvent,
) -> Option<(&'static str, serde_json::Value)> {
    Some(match event {
        PlatformEvent::OpenUrls(_) => ("app.openUrlsAvailable", serde_json::Value::Null),
        PlatformEvent::Tray(activation) => (
            "tray.activate",
            serde_json::json!({
                "trayId": activation.tray_id,
                "itemId": activation.item_id,
                "action": activation.action,
                "checked": activation.checked,
            }),
        ),
        PlatformEvent::GlobalShortcut(activation) => (
            "globalShortcut.activate",
            serde_json::json!({
                "id": activation.id,
                "action": activation.action,
                "activationToken": activation.activation_token,
            }),
        ),
        PlatformEvent::GlobalShortcutFailed(failure) => (
            "globalShortcut.failed",
            serde_json::json!({
                "id": failure.id,
                "action": failure.action,
                "message": failure.message,
            }),
        ),
        PlatformEvent::SingleInstance(activation) => (
            "singleInstance.activate",
            serde_json::json!({
                "policy": single_instance_policy_name(activation.policy),
                "arguments": activation.arguments.iter().map(|argument| argument.to_string_lossy()).collect::<Vec<_>>(),
                "workingDirectory": activation.working_directory.as_deref().map(std::path::Path::to_string_lossy),
                "activationToken": activation.activation_token,
            }),
        ),
        PlatformEvent::Notification { .. } => return None,
        PlatformEvent::Power(event) => power_event_payload(event),
    })
}

fn power_event_payload(event: PowerEvent) -> (&'static str, serde_json::Value) {
    match event {
        PowerEvent::Suspending => ("system.suspend", serde_json::Value::Null),
        PowerEvent::Resumed => ("system.resume", serde_json::Value::Null),
        PowerEvent::Locked => ("system.lock", serde_json::Value::Null),
        PowerEvent::Unlocked => ("system.unlock", serde_json::Value::Null),
        PowerEvent::Source(source) => ("system.powerSource", power_source_json(source)),
    }
}

pub(crate) fn power_source_json(source: PowerSource) -> serde_json::Value {
    serde_json::json!({
        "onBattery": source.on_battery,
        "batteryLevel": source.battery_level,
    })
}

fn single_instance_policy_name(policy: SingleInstancePolicy) -> &'static str {
    match policy {
        SingleInstancePolicy::AllowMultiple => "allowMultiple",
        SingleInstancePolicy::ReuseExisting => "reuseExisting",
        SingleInstancePolicy::FocusExisting => "focusExisting",
    }
}

pub(crate) fn prepare_bridge_command(command: &mut Command) {
    command.stdin(Stdio::piped());
    command.stdout(Stdio::piped());
}

struct RegisteredWindow {
    dispatcher: BridgeRequestDispatcher,
    listeners: Arc<WindowListeners>,
    reports: WindowReports,
    ready: crossbeam_channel::Sender<()>,
}

/// The open windows hosted by one shared `--sabine-osr-host` child process.
#[derive(Clone, Default)]
pub(crate) struct HostWindowRegistry {
    windows: Arc<Mutex<HashMap<WindowId, Arc<RegisteredWindow>>>>,
}

impl HostWindowRegistry {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn register(
        &self,
        window: WindowId,
        bridge_runtime: sabine_bridge::BridgeRuntime,
        activity: &sabine_bridge::ActivityRegistry,
        idle: &IdleWatches,
        emitter: &BridgeEventEmitter,
        writer: BridgeWriter,
        listeners: WindowListeners,
    ) -> crossbeam_channel::Receiver<()> {
        let (ready_sender, ready) = crossbeam_channel::bounded(1);
        let dispatcher = BridgeRequestDispatcher::new(
            window,
            bridge_runtime,
            activity.clone(),
            idle.clone(),
            emitter.clone(),
            writer,
        );
        let listeners = Arc::new(listeners);
        let reports = WindowReports::new(window, Arc::clone(&listeners), emitter.clone());
        let registered = Arc::new(RegisteredWindow {
            dispatcher,
            listeners,
            reports,
            ready: ready_sender,
        });
        crate::lock(&self.windows).insert(window, registered);
        ready
    }

    pub(crate) fn unregister(
        &self,
        window: WindowId,
        activity: &sabine_bridge::ActivityRegistry,
        idle: &IdleWatches,
        emitter: &BridgeEventEmitter,
    ) {
        let removed = crate::lock(&self.windows).remove(&window);
        if let Some(entry) = removed {
            finish_window(window, &entry, activity, idle, emitter);
        }
    }

    fn get(&self, window: WindowId) -> Option<Arc<RegisteredWindow>> {
        crate::lock(&self.windows).get(&window).cloned()
    }

    fn drain_all(&self) -> Vec<(WindowId, Arc<RegisteredWindow>)> {
        crate::lock(&self.windows).drain().collect()
    }
}

fn finish_window(
    window: WindowId,
    entry: &RegisteredWindow,
    activity: &sabine_bridge::ActivityRegistry,
    idle: &IdleWatches,
    emitter: &BridgeEventEmitter,
) {
    activity.release_window(window);
    idle.release_window(window);
    emitter.detach(window);
    entry.reports.closed();
}

/// Reads multiplexed bridge and lifecycle frames from the shared window host's
/// stdout and routes each frame to the owning window's handlers and listeners.
#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_host_reader(
    stdout: ChildStdout,
    registry: HostWindowRegistry,
    activity: sabine_bridge::ActivityRegistry,
    idle: IdleWatches,
    emitter: BridgeEventEmitter,
    process: SabineProcessHandle,
    window_closed: crossbeam_channel::Sender<WindowId>,
    child_exit: crossbeam_channel::Sender<u32>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let host = MultiplexedHost {
            registry: &registry,
            activity: &activity,
            idle: &idle,
            emitter: &emitter,
            quit: &|| {
                process.quit();
            },
            #[cfg(target_os = "linux")]
            closing: &|window| process.closing(window),
            on_closed: &|window| {
                let _ = window_closed.send(window);
                let _ = child_exit.send(window);
            },
        };
        host.read_requests(stdout);
        for (window, entry) in registry.drain_all() {
            finish_window(window, &entry, &activity, &idle, &emitter);
            let _ = window_closed.send(window);
        }
    })
}

struct MultiplexedHost<'a> {
    registry: &'a HostWindowRegistry,
    activity: &'a sabine_bridge::ActivityRegistry,
    idle: &'a IdleWatches,
    emitter: &'a BridgeEventEmitter,
    quit: &'a dyn Fn(),
    #[cfg(target_os = "linux")]
    closing: &'a dyn Fn(WindowId),
    on_closed: &'a dyn Fn(WindowId),
}

impl MultiplexedHost<'_> {
    fn read_requests(&self, stdout: ChildStdout) {
        let mut reader = BufReader::new(stdout);
        loop {
            let (window, frame) = match Frame::read_pipe(&mut reader) {
                Ok(Some(message)) => message,
                Ok(None) => break,
                Err(error) => {
                    sabine_runtime::report_error(
                        "bridge",
                        format!("stopped reading window host bridge frames: {error}"),
                    );
                    break;
                }
            };
            if window == 0 {
                if let Some(rest) = frame.line.strip_prefix(WINDOW_CLOSED_PREFIX) {
                    if let Ok(closed_window) = rest.trim().parse::<WindowId>() {
                        self.registry.unregister(
                            closed_window,
                            self.activity,
                            self.idle,
                            self.emitter,
                        );
                        (self.on_closed)(closed_window);
                    }
                    continue;
                }
                if let Some(rest) = frame.line.strip_prefix(WINDOW_FAILED_PREFIX)
                    && let Some((failed_window, message)) = rest.split_once('\t')
                {
                    sabine_runtime::report_error(
                        "window",
                        format!("window {failed_window} failed: {message}"),
                    );
                }
                continue;
            }
            let Some(entry) = self.registry.get(window) else {
                continue;
            };
            self.dispatch_window_frame(window, &entry, frame);
        }
    }

    fn dispatch_window_frame(&self, window: WindowId, entry: &RegisteredWindow, frame: Frame) {
        let line = frame.line.as_str();
        #[cfg(target_os = "linux")]
        if line == CLOSING_LINE {
            (self.closing)(window);
            return;
        }
        if line == "SABINE_OSR_READY" {
            let _ = entry.ready.try_send(());
        } else if line == FOCUSED_LINE {
            self.emitter.focused(window);
        } else if line == PAGE_STARTED_LINE || line == PAGE_LOST_LINE {
            entry.listeners.deliver(window, line);
        } else if let Some(displays) = line
            .strip_prefix(DISPLAYS_LINE)
            .and_then(|line| line.strip_prefix('\t'))
        {
            self.displays_reported(entry, displays);
        } else if line == QUIT_REQUESTED_LINE {
            (self.quit)();
        } else if line.starts_with(DIALOG_ANSWER_LINE) {
            self.emitter.answer_dialog(line);
        } else if let Some(items) = line.strip_prefix(APP_MENU_LINE) {
            self.emitter.share_app_menu(window, items.trim_start());
        } else if line.starts_with(REQUEST_PREFIX) {
            if let Some(request) = BridgeIpcRequest::parse(frame, window) {
                entry.dispatcher.submit(request);
            }
        } else {
            entry.reports.report(frame.line);
        }
    }

    fn displays_reported(&self, entry: &RegisteredWindow, json: &str) {
        let Ok(displays) = serde_json::from_str::<Vec<sabine_platform::Display>>(json) else {
            return;
        };
        if self.emitter.update_displays(&displays) {
            entry.reports.displays_changed(displays);
        }
    }
}

pub(crate) fn parse_host_control(line: &str) -> Option<(&str, &str)> {
    let mut parts = line.splitn(3, '\t');
    if parts.next()? != HOST_CONTROL_PREFIX {
        return None;
    }
    Some((parts.next()?, parts.next().unwrap_or("1")))
}

#[cfg(all(test, unix))]
mod tests {
    use std::io::Write;

    use sabine_bridge::{ActivityRegistry, BridgeRuntime};
    use thermal_commands::CommandHandlers;

    use super::*;
    use crate::bridge::listeners::run_in_order;
    use crate::window::{CLOSE_REQUESTED_LINE, CloseRequestListener};

    fn lines_after_close_request(allowed: bool) -> Vec<(WindowId, String)> {
        let mut window = Command::new("cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("cat");
        let window_id = 1;
        let mut host = Command::new("cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("cat");
        {
            let mut input = host.stdin.take().expect("stdin");
            Frame::write_for_window(&mut input, window_id, CLOSE_REQUESTED_LINE, None)
                .expect("write");
            input.flush().expect("flush");
        }
        let writer = BridgeWriter::spawn(window.stdin.take().expect("stdin"));
        let emitter = BridgeEventEmitter::default();
        let activity = ActivityRegistry::default();
        let idle = IdleWatches::default();
        emitter.attach(window_id, writer.clone(), &activity);
        let registry = HostWindowRegistry::default();
        let _ready = registry.register(
            window_id,
            BridgeRuntime::new(CommandHandlers::default()),
            &activity,
            &idle,
            &emitter,
            writer,
            WindowListeners {
                close_request: Some(CloseRequestListener::new(move |_| allowed)),
                ..WindowListeners::default()
            },
        );
        MultiplexedHost {
            registry: &registry,
            activity: &activity,
            idle: &idle,
            emitter: &emitter,
            quit: &|| {},
            #[cfg(target_os = "linux")]
            closing: &|_| {},
            on_closed: &|_| {},
        }
        .read_requests(host.stdout.take().expect("stdout"));
        let (answered, answer) = crossbeam_channel::bounded(1);
        run_in_order(move || {
            let _ = answered.send(());
        });
        answer.recv().expect("the listener answered");
        assert!(emitter.emit_to(window_id, "end", serde_json::Value::Null));
        let mut reader = BufReader::new(window.stdout.take().expect("stdout"));
        let mut lines = Vec::new();
        while let Some((target, frame)) = Frame::read_pipe(&mut reader).expect("frame") {
            let last = frame.line.starts_with("SABINE_BRIDGE_EVENT");
            lines.push((target, frame.line));
            if last {
                break;
            }
        }
        let _ = window.kill();
        let _ = window.wait();
        let _ = host.wait();
        lines
    }

    #[test]
    fn a_window_asked_to_close_closes_only_when_the_app_agrees() {
        let close = (1, format!("{HOST_CONTROL_PREFIX}\tclose\t1"));
        assert_eq!(lines_after_close_request(true).first(), Some(&close));
        assert_eq!(lines_after_close_request(false).len(), 1);
    }
}
