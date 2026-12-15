use std::{
    collections::{HashMap, HashSet},
    io::{self, Read},
    os::{fd::AsRawFd, unix::net::UnixStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use crossbeam_channel::Receiver;
use wayland_backend::client::WaylandError;
use wayland_client::{
    Connection, EventQueue, QueueHandle,
    globals::registry_queue_init,
    protocol::{
        wl_buffer::WlBuffer,
        wl_compositor::WlCompositor,
        wl_shm::{self, WlShm},
        wl_subcompositor::WlSubcompositor,
        wl_subsurface::WlSubsurface,
        wl_surface::WlSurface,
    },
};
use wayland_protocols::wp::{
    linux_dmabuf::zv1::client::zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
    viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
};

use super::buffers::DmabufBuffer;
use super::shm::ShmSurface;
use super::timing::FrameTiming;
use super::{Command, CompositorOutcome, DmabufFrame, LayerId, SoftwareFrame};
use crate::osr::accel::Dmabuf;
use crate::osr::host::input::InputLatency;
use crate::render::{DisplayList, cpu::CpuRasterizer};

struct ContentLayer {
    surface: WlSurface,
    subsurface: WlSubsurface,
    viewport: WpViewport,
    shm: ShmSurface,
    waiting: Option<DmabufFrame>,
    committed: Option<Committed>,
    position: (i32, i32),
    attached: bool,
}

impl ContentLayer {
    fn new(
        compositor: &WlCompositor,
        subcompositor: &WlSubcompositor,
        viewporter: &WpViewporter,
        parent: &WlSurface,
        handle: &QueueHandle<State>,
    ) -> Self {
        let surface = compositor.create_surface(handle, ());
        let subsurface = subcompositor.get_subsurface(&surface, parent, handle, ());
        subsurface.set_desync();
        let viewport = viewporter.get_viewport(&surface, handle, ());
        ignore_input(compositor, handle, &surface);
        Self {
            surface,
            subsurface,
            viewport,
            shm: ShmSurface::default(),
            waiting: None,
            committed: None,
            position: (0, 0),
            attached: false,
        }
    }

    fn detach(&mut self) {
        self.waiting = None;
        self.committed = None;
        if self.attached {
            self.attached = false;
            self.surface.attach(None, 0, 0);
            self.surface.commit();
        }
        self.shm.retire_all();
    }

    fn destroy(self) {
        self.viewport.destroy();
        self.subsurface.destroy();
        self.surface.destroy();
    }
}

struct UiLayer {
    surface: WlSurface,
    subsurface: WlSubsurface,
    viewport: WpViewport,
    shm: ShmSurface,
    visible: bool,
}

impl UiLayer {
    fn new(
        compositor: &WlCompositor,
        subcompositor: &WlSubcompositor,
        viewporter: &WpViewporter,
        parent: &WlSurface,
        handle: &QueueHandle<State>,
    ) -> Self {
        let surface = compositor.create_surface(handle, ());
        let subsurface = subcompositor.get_subsurface(&surface, parent, handle, ());
        subsurface.set_desync();
        let viewport = viewporter.get_viewport(&surface, handle, ());
        ignore_input(compositor, handle, &surface);
        Self {
            surface,
            subsurface,
            viewport,
            shm: ShmSurface::default(),
            visible: false,
        }
    }

    fn hide(&mut self) {
        if self.visible {
            self.visible = false;
            self.surface.attach(None, 0, 0);
            self.surface.commit();
            self.shm.retire_all();
        }
    }
}

#[derive(PartialEq)]
struct ChromeSignature {
    list: DisplayList,
    size: (u32, u32),
    scale_bits: u32,
}

impl ChromeSignature {
    fn new(list: DisplayList, size: (u32, u32), scale: f32) -> Self {
        Self {
            list,
            size,
            scale_bits: scale.to_bits(),
        }
    }
}

pub(super) struct State {
    pub(super) handle: QueueHandle<State>,
    parent: WlSurface,
    parent_shm: ShmSurface,
    main: ContentLayer,
    overlays: HashMap<Arc<str>, ContentLayer>,
    overlay_order: Vec<Arc<str>>,
    ui: UiLayer,
    compositor: WlCompositor,
    subcompositor: WlSubcompositor,
    viewporter: WpViewporter,
    shm: WlShm,
    pub(super) dmabuf: Option<ZwpLinuxDmabufV1>,
    pub(super) modifiers: HashSet<(u32, u64)>,
    pub(super) dmabuf_buffers: HashMap<u64, DmabufBuffer>,
    pub(super) creating: HashMap<u64, Arc<Dmabuf>>,
    transparent: bool,
    shown: bool,
    regions_changed: bool,
    dmabuf_failed: bool,
    rasterizer: CpuRasterizer,
    empty_images: HashMap<crate::render::ImageId, crate::render::BgraImage>,
    last_backdrop: Option<ChromeSignature>,
    last_ui: Option<ChromeSignature>,
    pub(super) timing: Option<FrameTiming>,
    report: Box<dyn Fn(CompositorOutcome) + Send>,
}

impl State {
    pub(super) fn connect(
        connection: &Connection,
        parent: WlSurface,
        transparent: bool,
        latency: Option<InputLatency>,
        report: Box<dyn Fn(CompositorOutcome) + Send>,
    ) -> Result<(EventQueue<Self>, Self), String> {
        let (globals, mut queue) =
            registry_queue_init::<Self>(connection).map_err(|error| error.to_string())?;
        let handle = queue.handle();
        let missing = |name: &str| format!("the compositor has no {name}");
        let compositor: WlCompositor = globals
            .bind(&handle, 4..=6, ())
            .map_err(|_| missing("wl_compositor 4"))?;
        let subcompositor: WlSubcompositor = globals
            .bind(&handle, 1..=1, ())
            .map_err(|_| missing("subsurfaces"))?;
        let shm: WlShm = globals
            .bind(&handle, 1..=1, ())
            .map_err(|_| missing("shared memory"))?;
        let viewporter: WpViewporter = globals
            .bind(&handle, 1..=1, ())
            .map_err(|_| missing("viewporter"))?;
        let dmabuf: Option<ZwpLinuxDmabufV1> = globals.bind(&handle, 3..=3, ()).ok();
        let timing = latency.map(|latency| FrameTiming::new(latency, &globals, &handle));
        let main = ContentLayer::new(&compositor, &subcompositor, &viewporter, &parent, &handle);
        let ui = UiLayer::new(&compositor, &subcompositor, &viewporter, &parent, &handle);
        main.subsurface.place_above(&parent);
        ui.subsurface.place_above(&main.surface);
        let mut state = Self {
            handle,
            parent,
            parent_shm: ShmSurface::default(),
            main,
            overlays: HashMap::new(),
            overlay_order: Vec::new(),
            ui,
            compositor,
            subcompositor,
            viewporter,
            shm,
            dmabuf,
            modifiers: HashSet::new(),
            dmabuf_buffers: HashMap::new(),
            creating: HashMap::new(),
            transparent,
            shown: false,
            regions_changed: false,
            dmabuf_failed: false,
            rasterizer: CpuRasterizer::new(),
            empty_images: HashMap::new(),
            last_backdrop: None,
            last_ui: None,
            timing,
            report,
        };
        queue
            .roundtrip(&mut state)
            .map_err(|error| error.to_string())?;
        Ok((queue, state))
    }

    pub(super) fn supports_dmabuf(&self) -> bool {
        self.dmabuf.is_some() && !self.modifiers.is_empty()
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::PresentDmabuf { id, frame } => self.present_dmabuf(id, frame),
            Command::PresentSoftware { id, frame } => self.present_software(id, frame),
            Command::HideLayer(id) => self.hide_layer(id),
            Command::StackOverlays(order) => {
                self.overlay_order = order;
                self.restack();
            }
            Command::RenderChrome {
                backdrop,
                ui,
                size,
                logical,
                scale,
                inputs,
            } => self.render_chrome(backdrop, ui, size, logical, scale, inputs),
            Command::RegionsChanged => self.regions_changed = true,
            Command::CommitWindow => {
                if self.shown {
                    self.parent.commit();
                }
            }
            Command::ClearLayers => self.clear_layers(),
        }
    }

    fn present_dmabuf(&mut self, id: LayerId, frame: DmabufFrame) {
        if self.dmabuf_failed {
            return;
        }
        self.forget_retired_buffers();
        let ready = self.dmabuf_buffers.contains_key(&frame.resource_id);
        if ready {
            if let Some(older) = self.take_waiting(&id) {
                self.drop_waiting(older);
            }
            self.show_dmabuf(&id, frame);
            return;
        }
        if !self.import_dmabuf(&frame) {
            return;
        }
        if let Some(replaced) = self.replace_waiting(&id, frame) {
            self.drop_waiting(replaced);
        }
    }

    fn present_software(&mut self, id: LayerId, frame: SoftwareFrame) {
        let format = if frame.transparent {
            wl_shm::Format::Argb8888
        } else {
            wl_shm::Format::Xrgb8888
        };
        let created = self.ensure_overlay_exists(&id);
        let layer = match &id {
            LayerId::Main => &mut self.main,
            LayerId::Overlay(name) => self.overlays.get_mut(name).expect("overlay exists"),
        };
        layer.waiting = None;
        layer.committed = None;
        let moved = layer.position != frame.position;
        if moved {
            layer.position = frame.position;
            layer
                .subsurface
                .set_position(frame.position.0, frame.position.1);
        }
        if let Err(error) = layer.shm.attach(
            &self.shm,
            &self.handle,
            &layer.surface,
            (frame.pixels.width, frame.pixels.height),
            format,
            &frame.pixels.bytes,
        ) {
            (self.report)(CompositorOutcome::Error(format!(
                "could not upload software frame: {error}"
            )));
            return;
        }
        layer.viewport.set_source(
            0.0,
            0.0,
            f64::from(frame.pixels.width),
            f64::from(frame.pixels.height),
        );
        if frame.destination.0 > 0 && frame.destination.1 > 0 {
            layer
                .viewport
                .set_destination(frame.destination.0, frame.destination.1);
        }
        if matches!(id, LayerId::Main)
            && let Some(timing) = self.timing.as_mut()
        {
            timing.track(&layer.surface, &self.handle, frame.inputs);
        }
        layer.surface.commit();
        layer.attached = true;
        if created {
            self.restack();
        } else if moved && self.shown {
            self.parent.commit();
        }
    }

    fn hide_layer(&mut self, id: LayerId) {
        match id {
            LayerId::Main => self.main.detach(),
            LayerId::Overlay(name) => {
                if let Some(layer) = self.overlays.remove(&name) {
                    layer.destroy();
                    if self.shown {
                        self.parent.commit();
                    }
                }
            }
        }
    }

    fn clear_layers(&mut self) {
        self.main.detach();
        for (_, layer) in self.overlays.drain() {
            layer.destroy();
        }
        self.ui.hide();
        self.last_ui = None;
        if self.shown {
            self.parent.commit();
        }
    }

    fn render_chrome(
        &mut self,
        backdrop: DisplayList,
        ui: DisplayList,
        size: (u32, u32),
        logical: (i32, i32),
        scale: f32,
        inputs: Vec<crate::osr::host::input::InputStamp>,
    ) {
        if size.0 == 0 || size.1 == 0 || logical.0 <= 0 || logical.1 <= 0 {
            return;
        }
        // 1. Update UI overlay subsurface above page & guests.
        if ui.commands.is_empty() {
            self.ui.hide();
            self.last_ui = None;
        } else {
            let sig = ChromeSignature::new(ui, size, scale);
            if self.last_ui.as_ref() != Some(&sig) {
                self.rasterizer
                    .render(&sig.list, &self.empty_images, size.0, size.1, scale);
                if let Err(error) = self.ui.shm.attach(
                    &self.shm,
                    &self.handle,
                    &self.ui.surface,
                    size,
                    wl_shm::Format::Argb8888,
                    self.rasterizer.pixels(),
                ) {
                    (self.report)(CompositorOutcome::Error(format!(
                        "could not upload UI overlay: {error}"
                    )));
                    return;
                }
                self.ui
                    .viewport
                    .set_source(0.0, 0.0, f64::from(size.0), f64::from(size.1));
                self.ui.viewport.set_destination(logical.0, logical.1);
                if let Some(timing) = self.timing.as_mut() {
                    timing.track(&self.ui.surface, &self.handle, inputs);
                }
                self.ui.surface.commit();
                self.ui.visible = true;
                self.last_ui = Some(sig);
            }
        }

        // 2. Update parent backdrop surface beneath page (the window's own wp_viewport
        //    scales it to the window's logical size). When backdrop has no draw
        //    commands, attach a 1x1 pixel buffer instead of a full-screen SHM buffer.
        let sig = ChromeSignature::new(backdrop, size, scale);
        let redraw = !self.shown || self.last_backdrop.as_ref() != Some(&sig);
        if redraw {
            let format = if self.transparent {
                wl_shm::Format::Argb8888
            } else {
                wl_shm::Format::Xrgb8888
            };
            let attach_result = if sig.list.commands.is_empty() {
                let bg = sig.list.background;
                let a = bg.a.clamp(0.0, 1.0);
                let pixel = [
                    (bg.b.clamp(0.0, 1.0) * a * 255.0).round() as u8,
                    (bg.g.clamp(0.0, 1.0) * a * 255.0).round() as u8,
                    (bg.r.clamp(0.0, 1.0) * a * 255.0).round() as u8,
                    (a * 255.0).round() as u8,
                ];
                self.parent_shm.attach(
                    &self.shm,
                    &self.handle,
                    &self.parent,
                    (1, 1),
                    format,
                    &pixel,
                )
            } else {
                self.rasterizer
                    .render(&sig.list, &self.empty_images, size.0, size.1, scale);
                self.parent_shm.attach(
                    &self.shm,
                    &self.handle,
                    &self.parent,
                    size,
                    format,
                    self.rasterizer.pixels(),
                )
            };
            if let Err(error) = attach_result {
                (self.report)(CompositorOutcome::Error(format!(
                    "could not upload window backdrop: {error}"
                )));
                return;
            }
            self.last_backdrop = Some(sig);
        }
        let regions_changed = std::mem::take(&mut self.regions_changed);
        if redraw || regions_changed {
            self.parent.commit();
        }
        if !self.shown {
            self.shown = true;
            (self.report)(CompositorOutcome::Shown);
        }
    }

    pub(super) fn show_waiting_for(&mut self, resource_id: u64) {
        if let Some(frame) = self
            .main
            .waiting
            .take_if(|frame| frame.resource_id == resource_id)
        {
            self.show_dmabuf(&LayerId::Main, frame);
        }
        let matching: Vec<Arc<str>> = self
            .overlays
            .iter()
            .filter(|(_, layer)| {
                layer
                    .waiting
                    .as_ref()
                    .is_some_and(|frame| frame.resource_id == resource_id)
            })
            .map(|(id, _)| Arc::clone(id))
            .collect();
        for overlay_id in matching {
            if let Some(frame) = self
                .overlays
                .get_mut(&overlay_id)
                .and_then(|layer| layer.waiting.take())
            {
                self.show_dmabuf(&LayerId::Overlay(overlay_id), frame);
            }
        }
    }

    pub(super) fn drop_waiting_for(&mut self, resource_id: u64) {
        if let Some(frame) = self
            .main
            .waiting
            .take_if(|frame| frame.resource_id == resource_id)
        {
            self.drop_waiting(frame);
        }
        let matching: Vec<Arc<str>> = self
            .overlays
            .iter()
            .filter(|(_, layer)| {
                layer
                    .waiting
                    .as_ref()
                    .is_some_and(|frame| frame.resource_id == resource_id)
            })
            .map(|(id, _)| Arc::clone(id))
            .collect();
        for overlay_id in matching {
            if let Some(frame) = self
                .overlays
                .get_mut(&overlay_id)
                .and_then(|layer| layer.waiting.take())
            {
                self.drop_waiting(frame);
            }
        }
    }

    pub(super) fn release_shm(&mut self, released: &WlBuffer) {
        if self.parent_shm.release(released)
            || self.ui.shm.release(released)
            || self.main.shm.release(released)
        {
            return;
        }
        for layer in self.overlays.values_mut() {
            if layer.shm.release(released) {
                return;
            }
        }
    }

    pub(super) fn fail_dmabuf(&mut self, reason: String) {
        if !self.dmabuf_failed {
            self.dmabuf_failed = true;
            (self.report)(CompositorOutcome::DmabufFailed(reason));
        }
    }

    fn show_dmabuf(&mut self, id: &LayerId, frame: DmabufFrame) {
        let (x, y, width, height) = frame.source;
        let (destination_width, destination_height) = frame.destination;
        let fits = x.saturating_add(width) <= frame.dmabuf.width
            && y.saturating_add(height) <= frame.dmabuf.height;
        if !fits || width == 0 || height == 0 || destination_width <= 0 || destination_height <= 0 {
            return;
        }
        if !self.dmabuf_buffers.contains_key(&frame.resource_id) {
            return;
        }
        let created = self.ensure_overlay_exists(id);
        let layer = match id {
            LayerId::Main => &mut self.main,
            LayerId::Overlay(name) => self.overlays.get_mut(name).expect("overlay exists"),
        };
        let moved = layer.position != frame.position;
        if moved {
            layer.position = frame.position;
            layer
                .subsurface
                .set_position(frame.position.0, frame.position.1);
        }
        let Some(buffer) = self.dmabuf_buffers.get_mut(&frame.resource_id) else {
            return;
        };
        buffer.release = Some(frame.release);
        layer.surface.attach(Some(&buffer.buffer), 0, 0);
        let committed = Committed {
            sequence: frame.sequence,
            source: frame.source,
            destination: frame.destination,
        };
        match layer.committed.replace(committed) {
            Some(previous) if committed.follows(previous) => {
                let damage = frame.damage;
                layer.surface.damage_buffer(
                    damage.x as i32,
                    damage.y as i32,
                    damage.width as i32,
                    damage.height as i32,
                );
            }
            _ => layer.surface.damage_buffer(0, 0, i32::MAX, i32::MAX),
        }
        layer.viewport.set_source(
            f64::from(x),
            f64::from(y),
            f64::from(width),
            f64::from(height),
        );
        layer
            .viewport
            .set_destination(destination_width, destination_height);
        if matches!(id, LayerId::Main)
            && let Some(timing) = self.timing.as_mut()
        {
            timing.track(&layer.surface, &self.handle, frame.inputs);
        }
        layer.surface.commit();
        layer.attached = true;
        if created {
            self.restack();
        } else if moved && self.shown {
            self.parent.commit();
        }
    }

    fn ensure_overlay_exists(&mut self, id: &LayerId) -> bool {
        let LayerId::Overlay(name) = id else {
            return false;
        };
        if self.overlays.contains_key(name) {
            return false;
        }
        let layer = ContentLayer::new(
            &self.compositor,
            &self.subcompositor,
            &self.viewporter,
            &self.parent,
            &self.handle,
        );
        self.overlays.insert(Arc::clone(name), layer);
        true
    }

    fn take_waiting(&mut self, id: &LayerId) -> Option<DmabufFrame> {
        match id {
            LayerId::Main => self.main.waiting.take(),
            LayerId::Overlay(name) => self
                .overlays
                .get_mut(name)
                .and_then(|layer| layer.waiting.take()),
        }
    }

    fn replace_waiting(&mut self, id: &LayerId, frame: DmabufFrame) -> Option<DmabufFrame> {
        let created = self.ensure_overlay_exists(id);
        let layer = match id {
            LayerId::Main => &mut self.main,
            LayerId::Overlay(name) => self.overlays.get_mut(name).expect("overlay exists"),
        };
        let replaced = layer.waiting.replace(frame);
        if created {
            self.restack();
        }
        replaced
    }

    fn drop_waiting(&mut self, frame: DmabufFrame) {
        if let Some(timing) = self.timing.as_mut() {
            timing.carry(frame.inputs);
        }
    }

    fn restack(&mut self) {
        self.main.subsurface.place_above(&self.parent);
        let mut top = &self.main.surface;
        let mut placed = HashSet::new();
        for name in &self.overlay_order {
            if let Some(layer) = self.overlays.get(name) {
                layer.subsurface.place_above(top);
                top = &layer.surface;
                placed.insert(Arc::clone(name));
            }
        }
        let mut extras: Vec<&Arc<str>> = self
            .overlays
            .keys()
            .filter(|name| !placed.contains(*name))
            .collect();
        extras.sort();
        for name in extras {
            if let Some(layer) = self.overlays.get(name) {
                layer.subsurface.place_above(top);
                top = &layer.surface;
            }
        }
        self.ui.subsurface.place_above(top);
        if self.shown {
            self.parent.commit();
        }
    }
}

#[derive(Clone, Copy)]
struct Committed {
    sequence: u64,
    source: (u32, u32, u32, u32),
    destination: (i32, i32),
}

impl Committed {
    fn follows(self, previous: Self) -> bool {
        previous.sequence.wrapping_add(1) == self.sequence
            && previous.source == self.source
            && previous.destination == self.destination
    }
}

impl Drop for State {
    fn drop(&mut self) {
        self.main.waiting = None;
        for (_, mut layer) in self.overlays.drain() {
            layer.waiting = None;
            layer.destroy();
        }
        for (_, buffer) in self.dmabuf_buffers.drain() {
            buffer.buffer.destroy();
        }
        self.ui.viewport.destroy();
        self.ui.subsurface.destroy();
        self.ui.surface.destroy();
        self.main.viewport.destroy();
        self.main.subsurface.destroy();
        self.main.surface.destroy();
        if let Some(dmabuf) = self.dmabuf.take() {
            dmabuf.destroy();
        }
        self.viewporter.destroy();
        self.subcompositor.destroy();
        if let Some(backend) = wayland_client::Proxy::backend(&self.parent).upgrade() {
            let _ = backend.flush();
        }
    }
}

/// Lets input on `surface` fall through to the window beneath it.
fn ignore_input(compositor: &WlCompositor, handle: &QueueHandle<State>, surface: &WlSurface) {
    let no_input = compositor.create_region(handle, ());
    surface.set_input_region(Some(&no_input));
    no_input.destroy();
}

pub(super) fn run(
    mut queue: EventQueue<State>,
    mut state: State,
    commands: Receiver<Command>,
    mut wake: UnixStream,
    stop: Arc<AtomicBool>,
) {
    let ended = loop {
        if let Err(error) = queue.dispatch_pending(&mut state) {
            break error.to_string();
        }
        let _ = queue.flush();
        let Some(guard) = queue.prepare_read() else {
            continue;
        };
        let connection_fd = guard.connection_fd().as_raw_fd();
        let [connection_ready, woken] = wait(connection_fd, wake.as_raw_fd());
        if connection_ready {
            match guard.read() {
                Ok(_) => {}
                Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => break error.to_string(),
            }
        } else {
            drop(guard);
        }
        if woken {
            let mut drained = [0; 64];
            while matches!(wake.read(&mut drained), Ok(read) if read > 0) {}
            if stop.load(Ordering::Acquire) {
                return;
            }
            for command in commands.try_iter() {
                state.handle(command);
            }
        }
    };
    (state.report)(CompositorOutcome::Error(format!(
        "the compositor connection failed: {ended}"
    )));
}

fn wait(connection: i32, wake: i32) -> [bool; 2] {
    let mut fds = [connection, wake].map(|fd| libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    });
    if unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) } < 0 {
        return [false, false];
    }
    fds.map(|fd| fd.revents != 0)
}
