use std::io::{BufRead, ErrorKind, Read};

use rustix::pipe::{PipeFlags, pipe_with};
use smithay_client_toolkit::data_device_manager::ReadPipe;
use smithay_client_toolkit::data_device_manager::data_device::{DataDeviceData, DataDeviceHandler};
use smithay_client_toolkit::data_device_manager::data_offer::{
    DataOfferHandler, DragOffer, receive_to_fd,
};
use smithay_client_toolkit::reexports::calloop::PostAction;
use wayland_client::protocol::wl_data_device::WlDataDevice;
use wayland_client::protocol::wl_data_device_manager::DndAction as WlDndAction;
use wayland_client::protocol::wl_data_offer::WlDataOffer;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Proxy, QueueHandle};

use crate::shell::{DndAction, DragData, DragId, DragKind, WindowEvent, WindowId};

use super::super::state::State;
use super::{HTML, PLAIN_TEXT, URI_LIST, wl_action};

/// A drag over one of the windows, from its first entry until it leaves or
/// its drop has been read.
pub(super) struct Session {
    pub id: DragId,
    pub window: WindowId,
    offer: WlDataOffer,
    serial: u32,
    mime_types: Vec<String>,
    source_actions: WlDndAction,
    selected_action: WlDndAction,
    accepted: bool,
    fetches: usize,
    phase: Phase,
}

#[derive(PartialEq, Eq)]
enum Phase {
    Hovering,
    Dropped,
    Concluding,
}

impl Session {
    fn set_actions(&mut self, actions: &[DndAction]) {
        let preferred = actions
            .iter()
            .map(|action| wl_action(*action))
            .find(|action| self.source_actions.intersects(*action));
        let all = actions
            .iter()
            .fold(WlDndAction::empty(), |all, action| all | wl_action(*action));
        if self.offer.version() >= 3 {
            self.offer
                .set_actions(all, preferred.unwrap_or(WlDndAction::empty()));
        }
        let accepted = preferred.and(self.mime_types.first().cloned());
        self.accepted = accepted.is_some();
        self.offer.accept(self.serial, accepted);
    }

    pub fn abort(self) {
        self.offer.destroy();
    }

    fn conclude(self) {
        if self.accepted && !self.selected_action.is_empty() && self.offer.version() >= 3 {
            self.offer.finish();
        }
        self.offer.destroy();
    }
}

impl State {
    pub fn fetch_drag(&mut self, id: DragId, kind: DragKind) -> bool {
        let Some(session) = self
            .dnd
            .incoming
            .values_mut()
            .find(|session| session.id == id)
        else {
            return false;
        };
        let wanted: &[&str] = match kind {
            DragKind::Uris => &[URI_LIST],
            DragKind::Text => &PLAIN_TEXT,
            DragKind::Html => &HTML,
        };
        let Some(mime) = session
            .mime_types
            .iter()
            .find(|mime| wanted.contains(&mime.as_str()))
            .cloned()
        else {
            return false;
        };
        let Ok((read, write)) = pipe_with(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK) else {
            return false;
        };
        let window = session.window;
        let mut buffer = Vec::new();
        let decode_mime = mime.clone();
        let inserted =
            self.loop_handle
                .insert_source(ReadPipe::from(read), move |_, file, state| {
                    // SAFETY: the pipe is only read here and stays open while the
                    // source is registered.
                    let file = unsafe { file.get_mut() };
                    match file.read_to_end(&mut buffer) {
                        Err(error) if error.kind() == ErrorKind::WouldBlock => {
                            return PostAction::Continue;
                        }
                        Ok(read) if read > 0 => return PostAction::Continue,
                        Ok(_) => {
                            if let Some(data) =
                                decode(kind, &decode_mime, std::mem::take(&mut buffer))
                            {
                                state.push(window, WindowEvent::DragData { id, data });
                            }
                        }
                        Err(_) => {}
                    }
                    state.fetch_done(id);
                    PostAction::Remove
                });
        if inserted.is_err() {
            return false;
        }
        session.accepted = true;
        session.offer.accept(session.serial, Some(mime.clone()));
        receive_to_fd(&session.offer, mime, write);
        session.fetches += 1;
        true
    }

    pub fn set_drag_actions(&mut self, id: DragId, actions: &[DndAction]) {
        if let Some(session) = self
            .dnd
            .incoming
            .values_mut()
            .find(|session| session.id == id)
        {
            session.set_actions(actions);
        }
    }

    /// Lets go of drops once the app had its turn to ask for their content
    /// and all it asked for has arrived.
    pub fn settle_drops(&mut self) {
        for session in self.dnd.incoming.values_mut() {
            if session.phase == Phase::Dropped {
                session.phase = Phase::Concluding;
            }
        }
        let done = self
            .dnd
            .incoming
            .iter()
            .filter(|(_, session)| session.phase == Phase::Concluding && session.fetches == 0)
            .map(|(device, _)| device.clone())
            .collect::<Vec<_>>();
        for device in done {
            if let Some(session) = self.dnd.incoming.remove(&device) {
                session.conclude();
            }
        }
    }

    fn fetch_done(&mut self, id: DragId) {
        if let Some(session) = self
            .dnd
            .incoming
            .values_mut()
            .find(|session| session.id == id)
        {
            session.fetches -= 1;
        }
    }

    fn drag_session(&mut self, device: &WlDataDevice) -> Option<&mut Session> {
        self.dnd.incoming.get_mut(&device.id())
    }
}

fn decode(kind: DragKind, mime: &str, bytes: Vec<u8>) -> Option<DragData> {
    Some(match kind {
        DragKind::Uris => DragData::Uris(
            bytes
                .lines()
                .map_while(Result::ok)
                .filter(|line| !line.starts_with('#'))
                .collect(),
        ),
        DragKind::Text => {
            let text = String::from_utf8(bytes).ok()?;
            DragData::Text(match mime.contains("text/plain") {
                true => text.replace("\r\n", "\n").replace('\r', "\n"),
                false => text,
            })
        }
        DragKind::Html => DragData::Html(String::from_utf8_lossy(&bytes).into_owned()),
    })
}

impl DataDeviceHandler for State {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        device: &WlDataDevice,
        x: f64,
        y: f64,
        surface: &WlSurface,
    ) {
        let Some(offer) = device
            .data::<DataDeviceData>()
            .and_then(DataDeviceData::drag_offer)
        else {
            return;
        };
        let Some(window) = self.window_id(surface) else {
            return;
        };
        let id = self.dnd.next_id();
        let mut session = Session {
            id,
            window,
            offer: offer.inner().clone(),
            serial: offer.serial,
            mime_types: offer.with_mime_types(<[String]>::to_vec),
            source_actions: offer.source_actions,
            selected_action: WlDndAction::empty(),
            accepted: false,
            fetches: 0,
            phase: Phase::Hovering,
        };
        session.set_actions(&[]);
        if let Some(old) = self.dnd.incoming.insert(device.id(), session) {
            old.abort();
        }
        let position = self.physical_position(window, (x, y));
        self.push(
            window,
            WindowEvent::DragEntered {
                id,
                position: Some(position),
            },
        );
    }

    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, device: &WlDataDevice) {
        let hovering = self
            .drag_session(device)
            .is_some_and(|session| session.phase == Phase::Hovering);
        if !hovering {
            return;
        }
        let Some(session) = self.dnd.incoming.remove(&device.id()) else {
            return;
        };
        self.push(session.window, WindowEvent::DragLeft { id: session.id });
        session.abort();
    }

    fn motion(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        device: &WlDataDevice,
        x: f64,
        y: f64,
    ) {
        let Some((id, window)) = self
            .drag_session(device)
            .map(|session| (session.id, session.window))
        else {
            return;
        };
        let position = self.physical_position(window, (x, y));
        self.push(window, WindowEvent::DragPosition { id, position });
    }

    fn selection(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}

    fn drop_performed(&mut self, _: &Connection, _: &QueueHandle<Self>, device: &WlDataDevice) {
        let Some(session) = self.drag_session(device) else {
            return;
        };
        session.phase = Phase::Dropped;
        let (id, window) = (session.id, session.window);
        self.push(window, WindowEvent::DragDropped { id });
    }
}

impl DataOfferHandler for State {
    fn source_actions(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        offer: &mut DragOffer,
        actions: WlDndAction,
    ) {
        if let Some(session) = self
            .dnd
            .incoming
            .values_mut()
            .find(|session| session.offer == *offer.inner())
        {
            session.source_actions = actions;
        }
    }

    fn selected_action(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        offer: &mut DragOffer,
        actions: WlDndAction,
    ) {
        if let Some(session) = self
            .dnd
            .incoming
            .values_mut()
            .find(|session| session.offer == *offer.inner())
        {
            session.selected_action = actions;
        }
    }
}
