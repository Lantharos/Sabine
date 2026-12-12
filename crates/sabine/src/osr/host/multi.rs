use std::{
    collections::HashMap,
    io::{Read, Write},
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
};

use sabine_platform::DisplayWatcher;
use thermal_desktop::AppearanceWatcher;

use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy},
    window::WindowId as WinitWindowId,
};

use super::config::OsrHostConfig;
use super::native::{OsrNativeHost, SharedHostServices};
use super::types::HostControl;
use crate::bridge::frame::{
    ALL_WINDOWS, Frame, HOST_FORCE_CLOSE_PREFIX, HOST_OPEN_PREFIX, HOST_QUIT_LINE,
    WINDOW_CLOSED_PREFIX, WINDOW_FAILED_PREFIX,
};
use crate::osr::control::ControlRelay;

/// Commands from the parent app process that span the shared window host.
enum HostProcessEvent {
    OpenWindow {
        window_id: u32,
        config: Box<OsrHostConfig>,
        relay: ControlRelay,
    },
    ForceClose(u32),
    WindowControl {
        window_id: u32,
        control: HostControl,
    },
    FrozenPageMessaged(u32),
    #[cfg(target_os = "linux")]
    SurfaceClaimed {
        window_id: u32,
        surface: u64,
        socket: std::os::fd::OwnedFd,
    },
    Quit,
}

/// Hosts every OSR window of an app inside a single `--sabine-osr-host`
/// process so windows share one winit event loop, display connection,
/// font system, and stdio bridge.
pub(super) struct MultiWindowHost {
    windows: Vec<OsrNativeHost>,
    proxy: EventLoopProxy,
    events: mpsc::Receiver<HostProcessEvent>,
    #[cfg(target_os = "linux")]
    host_events: mpsc::Sender<HostProcessEvent>,
    relays: Arc<Mutex<HashMap<u32, ControlRelay>>>,
    appearance: Rc<AppearanceWatcher>,
    display_generation: Arc<AtomicU64>,
    _display_watcher: DisplayWatcher,
    surfaces_ready: bool,
    #[cfg(target_os = "linux")]
    display_lost: bool,
    pub(super) failure: Option<String>,
    #[cfg(target_os = "linux")]
    closing_pages: Vec<(WinitWindowId, super::native::WaylandCompositor)>,
}

impl MultiWindowHost {
    pub(super) fn new(first_id: u32, first_config: OsrHostConfig, proxy: EventLoopProxy) -> Self {
        let relays = Arc::new(Mutex::new(HashMap::new()));
        let first_relay = ControlRelay::default();
        if let Ok(mut map) = relays.lock() {
            map.insert(first_id, first_relay.clone());
        }
        let appearance_proxy = proxy.clone();
        let appearance = Rc::new(AppearanceWatcher::start(move || appearance_proxy.wake_up()));
        let display_generation = Arc::new(AtomicU64::new(1));
        let display_watcher = start_display_watcher(Arc::clone(&display_generation), proxy.clone());
        let (host_sender, host_receiver) = mpsc::channel();
        #[cfg(target_os = "linux")]
        let host_events = host_sender.clone();
        start_parent_reader(host_sender, proxy.clone(), Arc::clone(&relays));
        let (sender, receiver) = mpsc::sync_channel(8);
        let first = OsrNativeHost::new(
            first_id,
            first_config,
            first_relay,
            sender,
            receiver,
            SharedHostServices {
                proxy: proxy.clone(),
                appearance: Rc::clone(&appearance),
                display_generation: Arc::clone(&display_generation),
            },
        );
        Self {
            windows: vec![first],
            proxy,
            events: host_receiver,
            #[cfg(target_os = "linux")]
            host_events,
            relays,
            appearance,
            display_generation,
            _display_watcher: display_watcher,
            surfaces_ready: false,
            #[cfg(target_os = "linux")]
            display_lost: false,
            failure: None,
            #[cfg(target_os = "linux")]
            closing_pages: Vec::new(),
        }
    }

    /// Hands each native surface the app claims to the window whose page
    /// made it.
    #[cfg(target_os = "linux")]
    pub(super) fn serve_surface_claims(&self, claims: std::os::fd::OwnedFd) {
        let events = self.host_events.clone();
        let proxy = self.proxy.clone();
        crate::surface::serve(claims, move |window_id, surface, socket| {
            let claimed = HostProcessEvent::SurfaceClaimed {
                window_id,
                surface,
                socket,
            };
            if events.send(claimed).is_ok() {
                proxy.wake_up();
            }
        });
    }

    fn process_host_events(&mut self, event_loop: &dyn ActiveEventLoop) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                HostProcessEvent::OpenWindow {
                    window_id,
                    config,
                    relay,
                } => {
                    let (sender, receiver) = mpsc::sync_channel(8);
                    let mut host = OsrNativeHost::new(
                        window_id,
                        *config,
                        relay,
                        sender,
                        receiver,
                        SharedHostServices {
                            proxy: self.proxy.clone(),
                            appearance: Rc::clone(&self.appearance),
                            display_generation: Arc::clone(&self.display_generation),
                        },
                    );
                    if self.surfaces_ready {
                        host.initialize(event_loop);
                    }
                    self.windows.push(host);
                }
                HostProcessEvent::ForceClose(window_id) => {
                    if let Some(window) = self
                        .windows
                        .iter_mut()
                        .find(|window| window.window_id == window_id)
                    {
                        window.force_close(event_loop);
                    }
                }
                HostProcessEvent::WindowControl { window_id, control } => {
                    if window_id == ALL_WINDOWS {
                        let count = self.windows.len();
                        let mut controls = Some(control);
                        for (index, window) in self.windows.iter_mut().enumerate() {
                            let Some(control) = (if index + 1 == count {
                                controls.take()
                            } else {
                                controls.as_ref().and_then(clone_broadcast_control)
                            }) else {
                                break;
                            };
                            let _ = window.apply_host_control(event_loop, control);
                        }
                    } else if let Some(window) = self
                        .windows
                        .iter_mut()
                        .find(|window| window.window_id == window_id)
                    {
                        let _ = window.apply_host_control(event_loop, control);
                    }
                }
                HostProcessEvent::FrozenPageMessaged(window_id) => {
                    if let Some(window) = self
                        .windows
                        .iter_mut()
                        .find(|window| window.window_id == window_id)
                    {
                        window.thaw("message");
                    }
                }
                #[cfg(target_os = "linux")]
                HostProcessEvent::SurfaceClaimed {
                    window_id,
                    surface,
                    socket,
                } => {
                    if let Some(window) = self
                        .windows
                        .iter_mut()
                        .find(|window| window.window_id == window_id)
                    {
                        window.connect_native_surface(surface, socket);
                    }
                }
                HostProcessEvent::Quit => {
                    for window in &mut self.windows {
                        let _ = window.apply_host_control(event_loop, HostControl::Quit);
                    }
                }
            }
        }
    }

    fn reap_closed(&mut self, event_loop: &dyn ActiveEventLoop) {
        let mut index = 0;
        while index < self.windows.len() {
            if !self.windows[index].closed {
                index += 1;
                continue;
            }
            let mut window = self.windows.remove(index);
            let window_id = window.window_id;
            if let Ok(mut map) = self.relays.lock() {
                map.remove(&window_id);
            }
            #[cfg(target_os = "linux")]
            self.closing_pages.append(&mut window.closing_pages);
            let failure = window.failure.take();
            drop(window);
            let mut output = std::io::stdout().lock();
            if let Some(error) = failure {
                let single_line = error.replace(['\r', '\n'], " ");
                let _ = Frame::write_for_window(
                    &mut output,
                    ALL_WINDOWS,
                    &format!("{WINDOW_FAILED_PREFIX}{window_id}\t{single_line}"),
                    None,
                );
                if self.windows.is_empty() && self.failure.is_none() {
                    self.failure = Some(error);
                }
            }
            let _ = Frame::write_for_window(
                &mut output,
                ALL_WINDOWS,
                &format!("{WINDOW_CLOSED_PREFIX}{window_id}"),
                None,
            );
            let _ = output.flush();
        }
        if self.windows.is_empty() {
            event_loop.exit();
        }
    }
}

impl ApplicationHandler for MultiWindowHost {
    fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.surfaces_ready = true;
        #[cfg(target_os = "linux")]
        if self.display_lost {
            self.display_lost = false;
            self.display_generation.fetch_add(1, Ordering::Release);
            self._display_watcher =
                start_display_watcher(Arc::clone(&self.display_generation), self.proxy.clone());
        }
        for window in &mut self.windows {
            window.initialize(event_loop);
        }
        self.process_host_events(event_loop);
        self.reap_closed(event_loop);
    }

    #[cfg(target_os = "linux")]
    fn destroy_surfaces(&mut self, _event_loop: &dyn ActiveEventLoop) {
        self.surfaces_ready = false;
        self.display_lost = true;
        for window in &mut self.windows {
            window.on_destroy_surfaces();
        }
    }

    fn proxy_wake_up(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.process_host_events(event_loop);
        for window in &mut self.windows {
            if !window.closed {
                window.on_proxy_wake_up(event_loop);
            }
        }
        self.reap_closed(event_loop);
    }

    fn window_event(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        id: WinitWindowId,
        event: WindowEvent,
    ) {
        #[cfg(target_os = "linux")]
        if matches!(event, WindowEvent::Destroyed) {
            self.closing_pages.retain(|(closed, _)| *closed != id);
            for window in &mut self.windows {
                window.closing_pages.retain(|(closed, _)| *closed != id);
            }
        }
        if let Some(window) = self
            .windows
            .iter_mut()
            .find(|window| window.window.as_ref().is_some_and(|w| w.id() == id))
        {
            window.on_window_event(event_loop, id, event);
        }
        self.reap_closed(event_loop);
    }

    #[cfg(target_os = "linux")]
    fn device_event(
        &mut self,
        _event_loop: &dyn ActiveEventLoop,
        _device_id: Option<winit::event::DeviceId>,
        event: winit::event::DeviceEvent,
    ) {
        for window in &mut self.windows {
            window.surface_device_event(&event);
        }
    }

    fn about_to_wait(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.process_host_events(event_loop);
        let mut soonest = None;
        for window in &mut self.windows {
            if !window.closed
                && let Some(deadline) = window.on_about_to_wait(event_loop)
            {
                soonest = Some(match soonest {
                    Some(current) => std::cmp::min(current, deadline),
                    None => deadline,
                });
            }
        }
        self.reap_closed(event_loop);
        if !self.windows.is_empty() {
            event_loop.set_control_flow(soonest.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
        }
    }
}

fn start_display_watcher(generation: Arc<AtomicU64>, proxy: EventLoopProxy) -> DisplayWatcher {
    DisplayWatcher::start(move || {
        generation.fetch_add(1, Ordering::Release);
        proxy.wake_up();
    })
}

/// Reads the initial `SABINE_HOST_OPEN\t<window_id>\t<config_json>` frame from
/// stdin ahead of the bridge messages that follow on the same pipe.
pub(super) fn read_initial_open(input: &mut impl Read) -> Result<(u32, OsrHostConfig), String> {
    let Some((_, frame)) = Frame::read_pipe(input).map_err(|error| error.to_string())? else {
        return Err("OSR host did not receive an initial window".to_string());
    };
    parse_open_line(&frame.line)
        .ok_or_else(|| "OSR host did not receive an initial window".to_string())
}

fn parse_open_line(line: &str) -> Option<(u32, OsrHostConfig)> {
    let rest = line.strip_prefix(HOST_OPEN_PREFIX)?;
    let (id, json) = rest.split_once('\t')?;
    let window_id = id.parse::<u32>().ok()?;
    let config = OsrHostConfig::from_json(json).ok()?;
    Some((window_id, config))
}

fn start_parent_reader(
    sender: mpsc::Sender<HostProcessEvent>,
    proxy: EventLoopProxy,
    relays: Arc<Mutex<HashMap<u32, ControlRelay>>>,
) {
    std::thread::spawn(move || {
        let mut input = std::io::stdin().lock();
        while let Ok(Some((window_id, frame))) = Frame::read_pipe(&mut input) {
            if window_id == ALL_WINDOWS && frame.body.is_none() {
                if frame.line == HOST_QUIT_LINE {
                    let _ = sender.send(HostProcessEvent::Quit);
                    proxy.wake_up();
                    continue;
                }
                if let Some((open_id, config)) = parse_open_line(&frame.line) {
                    let relay = ControlRelay::default();
                    if let Ok(mut map) = relays.lock() {
                        map.insert(open_id, relay.clone());
                    }
                    if sender
                        .send(HostProcessEvent::OpenWindow {
                            window_id: open_id,
                            config: Box::new(config),
                            relay,
                        })
                        .is_err()
                    {
                        break;
                    }
                    proxy.wake_up();
                    continue;
                }
                if let Some(rest) = frame.line.strip_prefix(HOST_FORCE_CLOSE_PREFIX)
                    && let Ok(close_id) = rest.trim().parse::<u32>()
                {
                    if sender.send(HostProcessEvent::ForceClose(close_id)).is_err() {
                        break;
                    }
                    proxy.wake_up();
                    continue;
                }
            }
            if frame.body.is_none()
                && let Some((command, value)) = crate::bridge::parse_host_control(&frame.line)
                && let Some(control) =
                    crate::osr::host::events::host_control_from_parts(command, value)
            {
                if sender
                    .send(HostProcessEvent::WindowControl { window_id, control })
                    .is_err()
                {
                    break;
                }
                proxy.wake_up();
                continue;
            }
            if window_id == ALL_WINDOWS {
                let snapshot: Vec<(u32, ControlRelay)> = relays
                    .lock()
                    .map(|map| map.iter().map(|(&id, r)| (id, r.clone())).collect())
                    .unwrap_or_default();
                let count = snapshot.len();
                let mut pending = Some(frame);
                for (index, (id, relay)) in snapshot.into_iter().enumerate() {
                    let message = if index + 1 == count {
                        pending.take().unwrap()
                    } else {
                        let source = pending.as_ref().unwrap();
                        Frame {
                            line: source.line.clone(),
                            body: source.body.clone(),
                        }
                    };
                    if relay.forward(message) {
                        if sender
                            .send(HostProcessEvent::FrozenPageMessaged(id))
                            .is_err()
                        {
                            return;
                        }
                        proxy.wake_up();
                    }
                }
            } else {
                let relay = relays
                    .lock()
                    .ok()
                    .and_then(|map| map.get(&window_id).cloned());
                if let Some(relay) = relay
                    && relay.forward(frame)
                {
                    if sender
                        .send(HostProcessEvent::FrozenPageMessaged(window_id))
                        .is_err()
                    {
                        break;
                    }
                    proxy.wake_up();
                }
            }
        }
        if sender.send(HostProcessEvent::Quit).is_ok() {
            proxy.wake_up();
        }
    });
}

/// Clones broadcastable `HostControl` variants for delivery to multiple windows
/// in a single host process.
fn clone_broadcast_control(control: &HostControl) -> Option<HostControl> {
    Some(match control {
        HostControl::Show => HostControl::Show,
        HostControl::Hide => HostControl::Hide,
        HostControl::Visible(visible) => HostControl::Visible(*visible),
        HostControl::Close => HostControl::Close,
        HostControl::Quit => HostControl::Quit,
        HostControl::Focus(token) => HostControl::Focus(token.clone()),
        HostControl::Regions(regions) => HostControl::Regions(regions.clone()),
        HostControl::SquareCorners(square) => HostControl::SquareCorners(*square),
        HostControl::Notify(notification) => HostControl::Notify(notification.clone()),
        HostControl::Print(files) => HostControl::Print(files.clone()),
        #[cfg(target_os = "windows")]
        HostControl::Badge(label) => HostControl::Badge(label.clone()),
        #[cfg(target_os = "windows")]
        HostControl::Progress(progress) => HostControl::Progress(*progress),
        HostControl::ActivityBegin(activity) => HostControl::ActivityBegin(activity.clone()),
        HostControl::ActivityEnd(activity) => HostControl::ActivityEnd(activity.clone()),
        HostControl::Permission(id, decision) => HostControl::Permission(*id, *decision),
        HostControl::Dialog(request) => HostControl::Dialog(request.clone()),
        HostControl::AppMenu(items) => HostControl::AppMenu(items.clone()),
    })
}
