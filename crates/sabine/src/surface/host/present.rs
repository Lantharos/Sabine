use std::{
    collections::{HashMap, HashSet},
    os::fd::{AsFd, AsRawFd, OwnedFd},
    sync::Arc,
};

use wayland_client::{
    Connection, EventQueue, QueueHandle,
    globals::registry_queue_init,
    protocol::{
        wl_buffer::WlBuffer, wl_callback::WlCallback, wl_shm::WlShm, wl_surface::WlSurface,
    },
};
use wayland_protocols::wp::{
    linux_dmabuf::zv1::client::{
        zwp_linux_buffer_params_v1, zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
    },
    linux_drm_syncobj::v1::client::{
        wp_linux_drm_syncobj_manager_v1::WpLinuxDrmSyncobjManagerV1,
        wp_linux_drm_syncobj_surface_v1::WpLinuxDrmSyncobjSurfaceV1,
        wp_linux_drm_syncobj_timeline_v1::WpLinuxDrmSyncobjTimelineV1,
    },
    viewporter::client::wp_viewport::WpViewport,
};

use super::Notices;
use super::checks;
use crate::media::beneath::Target;
use crate::surface::socket;
use crate::surface::types::{Damage, DmabufFormat, SurfaceEvent};
use crate::surface::wire::{Plane, Request, Sync};

/// Which part of the app's buffer shows and how large, as fractions of the
/// buffer and window units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placed {
    pub(crate) source: [f64; 4],
    pub(crate) destination: (i32, i32),
}

struct Buffer {
    wl: Option<WlBuffer>,
    size: (u32, u32),
    dmabuf: bool,
    attached: bool,
    kept: bool,
    forgotten: bool,
}

struct Present {
    buffer: u32,
    damage: Vec<Damage>,
    sync: Option<Sync>,
}

/// Shows an app's buffers on its surface beneath the page, from the
/// surface's own thread and event queue. The surface itself outlives it, as
/// the window destroys its subsurface first.
pub(crate) struct Presenter {
    pub(super) handle: QueueHandle<Presenter>,
    surface: WlSurface,
    viewport: WpViewport,
    app: Arc<OwnedFd>,
    notices: Notices,
    shm: WlShm,
    dmabuf: Option<ZwpLinuxDmabufV1>,
    syncobj: Option<WpLinuxDrmSyncobjManagerV1>,
    synced: Option<WpLinuxDrmSyncobjSurfaceV1>,
    pub(super) formats: HashSet<DmabufFormat>,
    pub(super) shm_formats: HashSet<u32>,
    buffers: HashMap<u32, Buffer>,
    timelines: HashMap<u32, WpLinuxDrmSyncobjTimelineV1>,
    held: Option<Present>,
    shown: Option<u32>,
    showing: bool,
    shown_size: Option<(u32, u32)>,
    placed: Option<Placed>,
    visible: bool,
    frame: Option<WlCallback>,
    owed: Option<u32>,
    drawn: bool,
}

impl Presenter {
    pub(super) fn connect(
        connection: &Connection,
        target: &Target,
        app: Arc<OwnedFd>,
        notices: Notices,
        visible: bool,
        placed: Option<Placed>,
    ) -> Result<(EventQueue<Self>, Self), String> {
        let (globals, mut queue) =
            registry_queue_init::<Self>(connection).map_err(|error| error.to_string())?;
        let handle = queue.handle();
        let mut presenter = Self {
            shm: globals
                .bind(&handle, 1..=1, ())
                .map_err(|_| "the compositor has no shared memory".to_string())?,
            dmabuf: globals.bind(&handle, 3..=3, ()).ok(),
            syncobj: globals.bind(&handle, 1..=1, ()).ok(),
            handle,
            surface: target.surface.clone(),
            viewport: target.viewport.clone(),
            app,
            notices,
            synced: None,
            formats: HashSet::new(),
            shm_formats: HashSet::new(),
            buffers: HashMap::new(),
            timelines: HashMap::new(),
            held: None,
            shown: None,
            showing: false,
            shown_size: None,
            placed,
            visible,
            frame: None,
            owed: None,
            drawn: false,
        };
        queue
            .roundtrip(&mut presenter)
            .map_err(|error| error.to_string())?;
        presenter.tell(SurfaceEvent::Ready {
            formats: presenter.formats.iter().copied().collect(),
            explicit_sync: presenter.syncobj.is_some(),
        });
        Ok((queue, presenter))
    }

    pub(super) fn request(&mut self, request: Request, fds: Vec<OwnedFd>) {
        match request {
            Request::Dmabuf {
                buffer,
                width,
                height,
                format,
                modifier,
                y_inverted,
                planes,
            } => {
                let format = DmabufFormat { format, modifier };
                let flags = if y_inverted {
                    zwp_linux_buffer_params_v1::Flags::YInvert
                } else {
                    zwp_linux_buffer_params_v1::Flags::empty()
                };
                match checks::dmabuf(self, width, height, format, &planes, &fds) {
                    Ok(()) => {
                        self.import_dmabuf(buffer, (width, height), format, flags, &planes, &fds)
                    }
                    Err(message) => self.fail(buffer, message),
                }
            }
            Request::Shm {
                buffer,
                offset,
                width,
                height,
                stride,
                format,
            } => match checks::shm(self, offset, width, height, stride, format, &fds) {
                Ok(size) => {
                    let pool = self.shm.create_pool(fds[0].as_fd(), size, &self.handle, ());
                    let wl = pool.create_buffer(
                        offset as i32,
                        width as i32,
                        height as i32,
                        stride as i32,
                        checks::shm_format(format),
                        &self.handle,
                        (),
                    );
                    pool.destroy();
                    self.buffers
                        .insert(buffer, Buffer::new(Some(wl), (width, height), false));
                }
                Err(message) => self.fail(buffer, message),
            },
            Request::Timeline(timeline) => match (&self.syncobj, checks::syncobj(&fds)) {
                (Some(manager), Ok(())) => {
                    let imported = manager.import_timeline(fds[0].as_fd(), &self.handle, ());
                    self.timelines.insert(timeline, imported);
                }
                (None, _) => self.fail(timeline, "the desktop has no explicit sync".into()),
                (_, Err(message)) => self.fail(timeline, message),
            },
            Request::Forget(buffer) => self.forget(buffer),
            Request::ForgetTimeline(timeline) => {
                if let Some(timeline) = self.timelines.remove(&timeline) {
                    timeline.destroy();
                }
            }
            Request::Present {
                buffer,
                damage,
                sync,
            } => self.present(Present {
                buffer,
                damage,
                sync,
            }),
            Request::Blur => self.notices.send(super::Notice::Blur),
            Request::UnlockPointer => self.notices.send(super::Notice::UnlockPointer),
        }
    }

    pub(super) fn place(&mut self, placed: Option<Placed>) {
        let was_placed = self.placed.is_some();
        self.placed = placed;
        match (placed, self.held.take()) {
            (Some(_), Some(present)) => self.present(present),
            (Some(_), None) => match self.shown {
                Some(shown) if !was_placed => self.reattach(shown),
                Some(_) => {
                    self.apply_viewport();
                    self.surface.commit();
                }
                None => {}
            },
            (None, held) => {
                self.held = held;
                if let Some(buffer) = self.shown.and_then(|shown| self.buffers.get_mut(&shown)) {
                    buffer.kept = true;
                }
                if std::mem::take(&mut self.showing) {
                    self.surface.attach(None, 0, 0);
                    self.surface.commit();
                }
            }
        }
    }

    pub(super) fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
        if visible && let Some(time) = self.owed.take() {
            self.tell(SurfaceEvent::Frame { time });
        }
    }

    pub(super) fn frame_done(&mut self, time: u32) {
        self.frame = None;
        if self.visible {
            self.tell(SurfaceEvent::Frame { time });
        } else {
            self.owed = Some(time);
        }
    }

    pub(super) fn buffer_created(&mut self, id: u32, wl: WlBuffer) {
        let Some(buffer) = self.buffers.get_mut(&id) else {
            wl.destroy();
            return;
        };
        if buffer.forgotten {
            wl.destroy();
            self.buffers.remove(&id);
            return;
        }
        buffer.wl = Some(wl);
        if self.held.as_ref().is_some_and(|held| held.buffer == id) && self.placed.is_some() {
            let present = self.held.take().expect("a present waits for the buffer");
            self.present(present);
        }
    }

    pub(super) fn buffer_failed(&mut self, id: u32) {
        self.buffers.remove(&id);
        if self.held.as_ref().is_some_and(|held| held.buffer == id) {
            self.held = None;
        }
        self.fail(id, "the desktop could not import the dma-buf".into());
    }

    pub(super) fn buffer_released(&mut self, wl: &WlBuffer) {
        let Some((&id, buffer)) = self
            .buffers
            .iter_mut()
            .find(|(_, buffer)| buffer.wl.as_ref() == Some(wl))
        else {
            return;
        };
        buffer.attached = false;
        if buffer.kept {
            return;
        }
        if buffer.forgotten {
            self.destroy(id);
        }
        self.tell(SurfaceEvent::Released(id));
    }

    /// Takes the surface's content away as the app goes.
    pub(super) fn clear(&mut self) {
        self.showing = false;
        self.surface.attach(None, 0, 0);
        self.surface.commit();
        for buffer in self.buffers.drain().filter_map(|(_, buffer)| buffer.wl) {
            buffer.destroy();
        }
        for timeline in self.timelines.drain().map(|(_, timeline)| timeline) {
            timeline.destroy();
        }
        if let Some(synced) = self.synced.take() {
            synced.destroy();
        }
        if let Some(dmabuf) = self.dmabuf.take() {
            dmabuf.destroy();
        }
        if let Some(syncobj) = self.syncobj.take() {
            syncobj.destroy();
        }
    }

    fn import_dmabuf(
        &mut self,
        id: u32,
        size: (u32, u32),
        format: DmabufFormat,
        flags: zwp_linux_buffer_params_v1::Flags,
        planes: &[Plane],
        fds: &[OwnedFd],
    ) {
        let dmabuf = self.dmabuf.as_ref().expect("checked for dma-buf support");
        let params = dmabuf.create_params(&self.handle, id);
        for (index, (plane, fd)) in planes.iter().zip(fds).enumerate() {
            params.add(
                fd.as_fd(),
                index as u32,
                plane.offset,
                plane.stride,
                (format.modifier >> 32) as u32,
                format.modifier as u32,
            );
        }
        params.create(size.0 as i32, size.1 as i32, format.format, flags);
        self.buffers.insert(id, Buffer::new(None, size, true));
    }

    fn present(&mut self, present: Present) {
        let Some(buffer) = self.buffers.get(&present.buffer) else {
            return self.fail(present.buffer, "the buffer does not exist".into());
        };
        if present.sync.is_some() && !buffer.dmabuf {
            return self.fail(present.buffer, "only dma-bufs can be synced".into());
        }
        let ready = buffer.wl.is_some();
        if let Some(older) = self.held.take()
            && older.buffer != present.buffer
            && Some(older.buffer) != self.shown
        {
            self.tell(SurfaceEvent::Released(older.buffer));
        }
        if self.placed.is_none() {
            self.supersede_kept(present.buffer);
        }
        if !ready || self.placed.is_none() {
            self.held = Some(present);
            return;
        }
        self.attach(present);
    }

    fn supersede_kept(&mut self, by: u32) {
        let Some(shown) = self.shown.filter(|&shown| shown != by) else {
            return;
        };
        let Some(buffer) = self.buffers.get_mut(&shown) else {
            return;
        };
        self.shown = None;
        buffer.kept = false;
        if !buffer.attached {
            if buffer.forgotten {
                self.destroy(shown);
            }
            self.tell(SurfaceEvent::Released(shown));
        }
    }

    fn attach(&mut self, present: Present) {
        if let Err(message) = self.apply_sync(present.sync) {
            return self.fail(present.buffer, message);
        }
        let surface = &self.surface;
        let buffer = self
            .buffers
            .get_mut(&present.buffer)
            .expect("a present names a buffer that exists");
        buffer.attached = true;
        buffer.kept = false;
        surface.attach(buffer.wl.as_ref(), 0, 0);
        let (width, height) = (buffer.size.0 as i32, buffer.size.1 as i32);
        let whole = self.shown_size != Some(buffer.size);
        self.shown_size = Some(buffer.size);
        for rect in present.damage.iter().filter(|_| !whole) {
            let x = rect.x.clamp(0, width);
            let y = rect.y.clamp(0, height);
            let right = rect.x.saturating_add(rect.width).clamp(x, width);
            let bottom = rect.y.saturating_add(rect.height).clamp(y, height);
            surface.damage_buffer(x, y, right - x, bottom - y);
        }
        if whole {
            surface.damage_buffer(0, 0, width, height);
        }
        let replaced = self.shown.replace(present.buffer);
        self.showing = true;
        self.apply_viewport();
        if self.frame.is_none() {
            self.frame = Some(surface.frame(&self.handle, ()));
        }
        surface.commit();
        if let Some(replaced) = replaced.filter(|&replaced| replaced != present.buffer) {
            self.release_kept(replaced);
        }
        if !std::mem::replace(&mut self.drawn, true) {
            self.notices.send(super::Notice::Drawn);
        }
    }

    fn reattach(&mut self, id: u32) {
        self.attach(Present {
            buffer: id,
            damage: vec![Damage::ALL],
            sync: None,
        });
    }

    fn release_kept(&mut self, id: u32) {
        if let Some(buffer) = self.buffers.get_mut(&id)
            && buffer.kept
        {
            buffer.kept = false;
            if !buffer.attached {
                self.tell(SurfaceEvent::Released(id));
            }
        }
    }

    fn apply_sync(&mut self, sync: Option<Sync>) -> Result<(), String> {
        let Some(sync) = sync else {
            if let Some(synced) = self.synced.take() {
                synced.destroy();
            }
            return Ok(());
        };
        let manager = self
            .syncobj
            .as_ref()
            .ok_or("the desktop has no explicit sync")?;
        let (Some(acquire), Some(release)) = (
            self.timelines.get(&sync.acquire.0),
            self.timelines.get(&sync.release.0),
        ) else {
            return Err("the timeline does not exist".into());
        };
        if sync.acquire.0 == sync.release.0 && sync.acquire.1 >= sync.release.1 {
            return Err("the release point must come after the acquire point".into());
        }
        let synced = self
            .synced
            .get_or_insert_with(|| manager.get_surface(&self.surface, &self.handle, ()));
        let split = |point: u64| ((point >> 32) as u32, point as u32);
        let (high, low) = split(sync.acquire.1);
        synced.set_acquire_point(acquire, high, low);
        let (high, low) = split(sync.release.1);
        synced.set_release_point(release, high, low);
        Ok(())
    }

    fn apply_viewport(&self) {
        let (Some(placed), Some(buffer)) = (
            self.placed,
            self.shown.and_then(|shown| self.buffers.get(&shown)),
        ) else {
            return;
        };
        let (width, height) = (f64::from(buffer.size.0), f64::from(buffer.size.1));
        let fixed =
            |value: f64, limit: f64| (value * 256.0).floor().clamp(0.0, limit * 256.0) / 256.0;
        let [x, y, w, h] = placed.source;
        let left = fixed(x * width, width);
        let top = fixed(y * height, height);
        let right = fixed((x + w) * width, width)
            .max(left + 1.0 / 256.0)
            .min(width);
        let bottom = fixed((y + h) * height, height)
            .max(top + 1.0 / 256.0)
            .min(height);
        let viewport = &self.viewport;
        viewport.set_source(left, top, right - left, bottom - top);
        viewport.set_destination(placed.destination.0.max(1), placed.destination.1.max(1));
    }

    fn forget(&mut self, id: u32) {
        let Some(buffer) = self.buffers.get_mut(&id) else {
            return;
        };
        if buffer.wl.is_none() || buffer.attached {
            buffer.forgotten = true;
            return;
        }
        self.destroy(id);
    }

    fn destroy(&mut self, id: u32) {
        if self.shown == Some(id) {
            self.shown = None;
        }
        if let Some(wl) = self.buffers.remove(&id).and_then(|buffer| buffer.wl) {
            wl.destroy();
        }
    }

    fn fail(&self, id: u32, message: String) {
        self.tell(SurfaceEvent::Failed { id, message });
    }

    fn tell(&self, event: SurfaceEvent) {
        let _ = socket::send(&*self.app, &event.encode(), &[], false);
    }

    pub(super) fn app_fd(&self) -> i32 {
        self.app.as_raw_fd()
    }
}

impl Buffer {
    fn new(wl: Option<WlBuffer>, size: (u32, u32), dmabuf: bool) -> Self {
        Self {
            wl,
            size,
            dmabuf,
            attached: false,
            kept: false,
            forgotten: false,
        }
    }
}
