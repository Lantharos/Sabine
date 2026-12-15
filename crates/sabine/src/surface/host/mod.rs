//! The window host's side of native surfaces: holes the page places, each a
//! Wayland subsurface beneath the page that its app's frames go to.

mod checks;
mod dispatch;
mod present;
mod worker;

use std::{collections::BTreeMap, ffi::c_void, os::fd::OwnedFd, sync::Arc};

use crossbeam_channel::{Receiver, Sender};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use sabine_platform::shell::Window;
use serde_json::json;

use crate::media::beneath::{MediaWayland, Placement};
use crate::media::{Events, Layout, MediaHole, PageRect, Viewport};
use present::Placed;
use worker::{Command, Worker};

use super::socket;
use super::types::SurfaceEvent;

type Noticed = (u64, u64, Notice);

pub(crate) enum Notice {
    Drawn,
    Blur,
    UnlockPointer,
    Gone,
}

/// Where a surface's thread tells its window what happened.
#[derive(Clone)]
pub(crate) struct Notices {
    id: u64,
    claim: u64,
    sender: Sender<Noticed>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Notices {
    fn send(&self, notice: Notice) {
        if self.sender.send((self.id, self.claim, notice)).is_ok() {
            (self.wake)();
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct SurfaceOptions {
    pub(crate) input: bool,
    pub(crate) inhibit_shortcuts: bool,
}

struct Session {
    options: SurfaceOptions,
    events: Events,
    hovered: bool,
    rect: Option<PageRect>,
    layout: Option<Layout>,
    app: Option<App>,
}

struct App {
    claim: u64,
    socket: Arc<OwnedFd>,
    mounted: Option<(Placement, Worker)>,
    drawn: bool,
    visible: bool,
    size: Option<(u32, u32, u64)>,
}

impl Session {
    fn takes_input_at(&self, x: f64, y: f64) -> bool {
        let Some(layout) = self.layout else {
            return false;
        };
        let bounds = layout.hole.bounds;
        let inside = x >= bounds.x
            && y >= bounds.y
            && x < bounds.x + bounds.width
            && y < bounds.y + bounds.height;
        inside && self.options.input && self.app.is_some()
    }
}

/// The native surfaces of one window.
pub(crate) struct SurfaceHost {
    wayland: Option<MediaWayland>,
    window: Option<(*mut c_void, *mut c_void)>,
    viewport: Option<Viewport>,
    occluded: bool,
    sessions: BTreeMap<u64, Session>,
    next_id: u64,
    claims: u64,
    changed: bool,
    notices: (Sender<Noticed>, Receiver<Noticed>),
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl SurfaceHost {
    pub(crate) fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            wayland: None,
            window: None,
            viewport: None,
            occluded: false,
            sessions: BTreeMap::new(),
            next_id: 0,
            claims: 0,
            changed: false,
            notices: crossbeam_channel::unbounded(),
            wake: Arc::new(wake),
        }
    }

    pub(crate) fn create(
        &mut self,
        options: SurfaceOptions,
        events: impl FnOnce(u64) -> Events,
    ) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.sessions.insert(
            id,
            Session {
                options,
                events: events(id),
                hovered: false,
                rect: None,
                layout: None,
                app: None,
            },
        );
        id
    }

    pub(crate) fn destroy(&mut self, id: u64) -> bool {
        let Some(session) = self.sessions.remove(&id) else {
            return false;
        };
        self.changed |= session.app.is_some_and(|app| app.drawn);
        self.flush();
        true
    }

    pub(crate) fn options(&mut self, id: u64) -> Option<&mut SurfaceOptions> {
        self.sessions
            .get_mut(&id)
            .map(|session| &mut session.options)
    }

    /// Whether the page's own hit testing puts the pointer on surface `id`,
    /// rather than on something the page shows over it.
    pub(crate) fn set_hovered(&mut self, id: u64, hovered: bool) -> bool {
        let Some(session) = self.sessions.get_mut(&id) else {
            return false;
        };
        session.hovered = hovered;
        true
    }

    pub(crate) fn set_rect(&mut self, id: u64, rect: Option<PageRect>) -> bool {
        let Some(session) = self.sessions.get_mut(&id) else {
            return false;
        };
        session.rect = rect;
        self.relayout(id);
        self.flush();
        true
    }

    /// Connects the app that claimed surface `id`, or turns it away when the
    /// page has no such surface.
    pub(crate) fn connect(&mut self, id: u64, socket: OwnedFd) {
        let Some(session) = self.sessions.get_mut(&id) else {
            return;
        };
        self.claims += 1;
        session.layout = None;
        session.app = Some(App {
            claim: self.claims,
            socket: Arc::new(socket),
            mounted: None,
            drawn: false,
            visible: false,
            size: None,
        });
        (session.events)(json!({ "type": "connect" }));
        self.mount(id);
        self.relayout(id);
        self.flush();
    }

    pub(crate) fn attach(&mut self, window: &Window, viewport: Viewport) {
        let (Ok(RawDisplayHandle::Wayland(display)), Ok(RawWindowHandle::Wayland(surface))) = (
            window.display_handle().map(|handle| handle.as_raw()),
            window.window_handle().map(|handle| handle.as_raw()),
        ) else {
            return;
        };
        self.window = Some((display.display.as_ptr(), surface.surface.as_ptr()));
        self.viewport = Some(viewport);
        let ids = self.sessions.keys().copied().collect::<Vec<_>>();
        for id in ids {
            self.mount(id);
            self.relayout(id);
        }
        self.flush();
    }

    pub(crate) fn detach(&mut self) {
        for session in self.sessions.values_mut() {
            session.layout = None;
            if let Some(app) = &mut session.app {
                app.mounted = None;
            }
        }
        let ids = self.sessions.keys().copied().collect::<Vec<_>>();
        for id in ids {
            self.tell_visibility(id);
        }
        self.window = None;
        self.changed = true;
        self.flush();
    }

    /// The window's display went away with every surface on it; apps claim
    /// their surfaces again on the next one.
    pub(crate) fn disconnect(&mut self) {
        for session in self.sessions.values_mut() {
            session.layout = None;
            if session.app.take().is_some() {
                (session.events)(json!({ "type": "disconnect" }));
            }
        }
        self.wayland = None;
        self.window = None;
        self.changed = true;
    }

    /// Forgets every surface, as when the page that made them goes away.
    pub(crate) fn clear(&mut self) {
        if !self.sessions.is_empty() {
            self.sessions.clear();
            self.changed = true;
            self.flush();
        }
    }

    pub(crate) fn set_viewport(&mut self, viewport: Viewport) {
        if self.viewport == Some(viewport) {
            return;
        }
        self.viewport = Some(viewport);
        let ids = self.sessions.keys().copied().collect::<Vec<_>>();
        for id in ids {
            self.relayout(id);
        }
        self.flush();
    }

    pub(crate) fn set_occluded(&mut self, occluded: bool) {
        if self.occluded != occluded {
            self.occluded = occluded;
            let ids = self.sessions.keys().copied().collect::<Vec<_>>();
            for id in ids {
                self.tell_visibility(id);
            }
        }
    }

    /// Window areas where the page shows an app's frames.
    pub(crate) fn holes(&self) -> impl Iterator<Item = MediaHole> + '_ {
        self.sessions.values().filter_map(|session| {
            let drawn = session.app.as_ref().is_some_and(|app| app.drawn);
            let hole = session.layout.filter(|_| drawn)?.hole;
            Some(MediaHole {
                radius: 0.0,
                ..hole
            })
        })
    }

    /// Whether the holes changed since the last call.
    pub(crate) fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// What the surfaces' threads reported since the last call, by surface.
    pub(crate) fn take_notices(&mut self) -> Vec<(u64, Notice)> {
        let mut current = Vec::new();
        for (id, claim, notice) in self.notices.1.try_iter() {
            let Some(session) = self
                .sessions
                .get_mut(&id)
                .filter(|session| session.app.as_ref().is_some_and(|app| app.claim == claim))
            else {
                continue;
            };
            match notice {
                Notice::Drawn => {
                    if let Some(app) = &mut session.app {
                        app.drawn = true;
                        self.changed = true;
                    }
                }
                Notice::Gone => {
                    session.layout = None;
                    if let Some(app) = session.app.take() {
                        self.changed |= app.drawn;
                        (session.events)(json!({ "type": "disconnect" }));
                    }
                }
                Notice::Blur | Notice::UnlockPointer => {}
            }
            current.push((id, notice));
        }
        current
    }

    /// The surface taking input under a window point, in window units: one
    /// the page hit-tests the pointer onto, where nothing covers it.
    pub(crate) fn input_at(&self, x: f64, y: f64) -> Option<u64> {
        self.sessions
            .iter()
            .find(|(_, session)| session.hovered && session.takes_input_at(x, y))
            .map(|(&id, _)| id)
    }

    /// Whether a surface taking input lies under a window point, whether or
    /// not the page shows something over it there.
    pub(crate) fn input_beneath(&self, x: f64, y: f64) -> bool {
        self.sessions
            .values()
            .any(|session| session.takes_input_at(x, y))
    }

    /// A window point in physical pixels from the top left of surface `id`.
    pub(crate) fn local_point(&self, id: u64, x: f64, y: f64) -> Option<(f64, f64)> {
        let layout = self.sessions.get(&id)?.layout?;
        Some((
            (x - layout.bounds.x) * layout.scale,
            (y - layout.bounds.y) * layout.scale,
        ))
    }

    /// Sends an event to the app of surface `id`, dropping it when the app
    /// fell so far behind that waiting would stall the window.
    pub(crate) fn tell(&self, id: u64, event: &SurfaceEvent) {
        if let Some(app) = self
            .sessions
            .get(&id)
            .and_then(|session| session.app.as_ref())
        {
            let _ = socket::send(&*app.socket, &event.encode(), &[], false);
        }
    }

    pub(crate) fn emit(&self, id: u64, payload: serde_json::Value) {
        if let Some(session) = self.sessions.get(&id) {
            (session.events)(payload);
        }
    }

    fn mount(&mut self, id: u64) {
        let Some((display, parent)) = self.window else {
            return;
        };
        let Some(app) = self
            .sessions
            .get_mut(&id)
            .and_then(|session| session.app.as_mut())
            .filter(|app| app.mounted.is_none())
        else {
            return;
        };
        let wayland = match &mut self.wayland {
            Some(wayland) => wayland,
            None => match unsafe { MediaWayland::connect(display) } {
                Ok(wayland) => self.wayland.insert(wayland),
                Err(error) => return sabine_runtime::report_error("surface", error),
            },
        };
        let mounted = unsafe { wayland.create_surface(parent) }.and_then(|(placement, target)| {
            let notices = Notices {
                id,
                claim: app.claim,
                sender: self.notices.0.clone(),
                wake: Arc::clone(&self.wake),
            };
            Worker::spawn(
                wayland.connection().clone(),
                target,
                Arc::clone(&app.socket),
                notices,
                false,
                None,
            )
            .map(|worker| (placement, worker))
            .map_err(|error| error.to_string())
        });
        match mounted {
            Ok(mounted) => {
                app.mounted = Some(mounted);
                app.visible = false;
                if let Some(session) = self.sessions.get_mut(&id) {
                    session.layout = None;
                }
            }
            Err(error) => sabine_runtime::report_error("surface", error),
        }
    }

    fn relayout(&mut self, id: u64) {
        let viewport = self.viewport;
        let Some(session) = self.sessions.get_mut(&id) else {
            return;
        };
        let Some(app) = session.app.as_mut().filter(|app| app.mounted.is_some()) else {
            session.layout = None;
            return self.tell_visibility(id);
        };
        let layout = session
            .rect
            .zip(viewport)
            .and_then(|(rect, viewport)| rect.layout(viewport));
        if layout != session.layout {
            session.layout = layout;
            if let Some((placement, worker)) = &app.mounted {
                if let Some(layout) = layout {
                    placement
                        .subsurface
                        .set_position(layout.hole.surface.x, layout.hole.surface.y);
                }
                worker.send(Command::Place(layout.map(placed)));
            }
            self.changed |= app.drawn;
            if let Some(layout) = layout {
                let size = (
                    (layout.bounds.width * layout.scale).round() as u32,
                    (layout.bounds.height * layout.scale).round() as u32,
                    layout.scale.to_bits(),
                );
                if app.size != Some(size) {
                    app.size = Some(size);
                    let event = SurfaceEvent::Resized {
                        width: size.0,
                        height: size.1,
                        scale: layout.scale,
                    };
                    let _ = socket::send(&*app.socket, &event.encode(), &[], false);
                }
            }
        }
        self.tell_visibility(id);
    }

    fn tell_visibility(&mut self, id: u64) {
        let occluded = self.occluded;
        let Some(session) = self.sessions.get_mut(&id) else {
            return;
        };
        let visible = session.layout.is_some() && !occluded;
        let Some(app) = session.app.as_mut().filter(|app| app.visible != visible) else {
            return;
        };
        app.visible = visible;
        if let Some((_, worker)) = &app.mounted {
            worker.send(Command::Visible(visible));
        }
        let _ = socket::send(
            &*app.socket,
            &SurfaceEvent::Visible(visible).encode(),
            &[],
            false,
        );
    }

    fn flush(&mut self) {
        if let Some(wayland) = &mut self.wayland {
            wayland.flush();
        }
    }
}

fn placed(layout: Layout) -> Placed {
    let bounds = layout.bounds;
    let surface = layout.hole.surface;
    Placed {
        source: [
            ((f64::from(surface.x) - bounds.x) / bounds.width).clamp(0.0, 1.0),
            ((f64::from(surface.y) - bounds.y) / bounds.height).clamp(0.0, 1.0),
            (f64::from(surface.width) / bounds.width).clamp(0.0, 1.0),
            (f64::from(surface.height) / bounds.height).clamp(0.0, 1.0),
        ],
        destination: (surface.width, surface.height),
    }
}
