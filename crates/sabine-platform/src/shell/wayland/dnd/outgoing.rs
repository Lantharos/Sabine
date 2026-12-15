use std::fs::File;
use std::io::Write;
use std::os::fd::OwnedFd;
use std::sync::Arc;

use smithay_client_toolkit::data_device_manager::WritePipe;
use smithay_client_toolkit::data_device_manager::data_source::{DataSourceHandler, DragSource};
use smithay_client_toolkit::seat::pointer::PointerData;
use wayland_client::protocol::wl_data_device_manager::DndAction as WlDndAction;
use wayland_client::protocol::wl_data_source::WlDataSource;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Proxy, QueueHandle};

use crate::shell::{DndAction, DragIcon, DragId, OutgoingDrag, WindowEvent, WindowId};

use super::super::cursor::{Image, PointerExtra};
use super::super::state::State;
use super::{HTML, PLAIN_TEXT, URI_LIST, action, wl_action};

/// A drag leaving one of the windows, kept until the receiver is done.
pub(super) struct Outgoing {
    id: DragId,
    window: WindowId,
    source: DragSource,
    payload: Arc<OutgoingDrag>,
    selected_action: WlDndAction,
    icon: Option<(WlSurface, Image)>,
}

impl Drop for Outgoing {
    fn drop(&mut self) {
        if let Some((surface, _)) = self.icon.take() {
            surface.destroy();
        }
    }
}

impl State {
    pub fn start_drag(
        &mut self,
        window: WindowId,
        drag: OutgoingDrag,
        actions: &[DndAction],
        icon: Option<DragIcon>,
    ) -> Result<DragId, String> {
        let manager = self
            .data_devices
            .as_ref()
            .ok_or("the compositor has no data device manager")?;
        let origin = self
            .windows
            .get(&window)
            .ok_or("the window is gone")?
            .lock()
            .surface()
            .clone();
        let (device, serial) = self
            .seats
            .values()
            .filter_map(|seat| {
                let device = seat.data_device.as_ref()?;
                let data = seat
                    .pointer
                    .as_ref()?
                    .pointer()
                    .data::<PointerData<PointerExtra>>()?;
                Some((
                    device,
                    data.latest_button_serial(),
                    seat.pointer_focus == Some(window),
                ))
            })
            .max_by_key(|(_, _, focused)| *focused)
            .map(|(device, serial, _)| (device, serial.unwrap_or_default()))
            .ok_or("no seat has a pointer to drag with")?;
        let mut mime_types = drag
            .mime_types
            .iter()
            .map(|(mime, _)| mime.clone())
            .collect::<Vec<_>>();
        if !drag.uris.is_empty() {
            mime_types.push(URI_LIST.to_owned());
        }
        if drag.text.is_some() {
            mime_types.extend(PLAIN_TEXT.map(str::to_owned));
        }
        if drag.html.is_some() {
            mime_types.extend(HTML.map(str::to_owned));
        }
        let actions = actions
            .iter()
            .fold(WlDndAction::empty(), |all, action| all | wl_action(*action));
        let source = manager.create_drag_and_drop_source(&self.context.queue, mime_types, actions);
        let icon = icon.and_then(|icon| self.drag_icon(icon));
        source.start_drag(
            device,
            &origin,
            icon.as_ref().map(|(surface, _)| surface),
            serial,
        );
        if let Some((surface, image)) = &icon {
            surface.damage_buffer(0, 0, image.width, image.height);
            surface.commit();
        }
        let id = self.dnd.next_id();
        self.dnd.outgoing = Some(Outgoing {
            id,
            window,
            source,
            payload: Arc::new(drag),
            selected_action: WlDndAction::empty(),
            icon,
        });
        Ok(id)
    }

    fn drag_icon(&self, icon: DragIcon) -> Option<(WlSurface, Image)> {
        let image = Image::new(
            &self.shm,
            &self.context.queue,
            &icon.rgba,
            icon.width,
            icon.height,
        )
        .inspect_err(|error| log::warn!("Can't upload the drag icon: {error}"))
        .ok()?;
        let surface = self.context.compositor.create_surface(&self.context.queue);
        if surface.version() >= 5 {
            surface.attach(Some(&image.buffer), 0, 0);
            surface.offset(icon.offset_x, icon.offset_y);
        } else {
            surface.attach(Some(&image.buffer), icon.offset_x, icon.offset_y);
        }
        Some((surface, image))
    }

    fn outgoing(&mut self, source: &WlDataSource) -> Option<&mut Outgoing> {
        self.dnd
            .outgoing
            .as_mut()
            .filter(|outgoing| outgoing.source.inner() == source)
    }
}

impl DataSourceHandler for State {
    fn accept_mime(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataSource,
        _: Option<String>,
    ) {
    }

    fn send_request(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        source: &WlDataSource,
        mime: String,
        pipe: WritePipe,
    ) {
        let Some(payload) = self
            .outgoing(source)
            .map(|outgoing| outgoing.payload.clone())
        else {
            return;
        };
        std::thread::spawn(move || {
            let Some(bytes) = content(&payload, &mime) else {
                return;
            };
            let fd = OwnedFd::from(pipe);
            if rustix::io::ioctl_fionbio(&fd, false).is_ok() {
                let _ = File::from(fd).write_all(&bytes);
            }
        });
    }

    fn cancelled(&mut self, _: &Connection, _: &QueueHandle<Self>, source: &WlDataSource) {
        if self.outgoing(source).is_none() {
            return;
        }
        if let Some(outgoing) = self.dnd.outgoing.take() {
            self.push(
                outgoing.window,
                WindowEvent::OutgoingDragCanceled { id: outgoing.id },
            );
        }
    }

    fn dnd_dropped(&mut self, _: &Connection, _: &QueueHandle<Self>, source: &WlDataSource) {
        let Some(outgoing) = self.outgoing(source) else {
            return;
        };
        let (id, window, selected) = (outgoing.id, outgoing.window, outgoing.selected_action);
        self.push(
            window,
            WindowEvent::OutgoingDragDropped {
                id,
                action: action(selected),
            },
        );
    }

    fn dnd_finished(&mut self, _: &Connection, _: &QueueHandle<Self>, source: &WlDataSource) {
        if self.outgoing(source).is_some() {
            self.dnd.outgoing = None;
        }
    }

    fn action(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        source: &WlDataSource,
        action: WlDndAction,
    ) {
        if let Some(outgoing) = self.outgoing(source) {
            outgoing.selected_action = action;
        }
    }
}

/// The bytes a receiver asked for, made on the thread that sends them.
fn content(drag: &OutgoingDrag, mime: &str) -> Option<Vec<u8>> {
    if let Some((_, make)) = drag.mime_types.iter().find(|(offered, _)| offered == mime) {
        return make();
    }
    if mime == URI_LIST {
        return Some(
            drag.uris
                .iter()
                .flat_map(|uri| [uri.as_bytes(), b"\r\n"])
                .flatten()
                .copied()
                .collect(),
        );
    }
    if PLAIN_TEXT.contains(&mime) {
        return drag.text.clone().map(String::into_bytes);
    }
    if HTML.contains(&mime) {
        return drag.html.clone().map(String::into_bytes);
    }
    None
}
