mod buffers;
mod dispatch;
mod page;
mod shm;
mod timing;
mod worker;

use std::{
    ffi::c_void,
    io::Write,
    os::unix::net::UnixStream,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};

use crossbeam_channel::Sender;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use sabine_platform::shell::Window;
use wayland_backend::client::{Backend, ObjectId};
use wayland_client::{Connection, Proxy, protocol::wl_surface::WlSurface};

use crate::osr::accel::Dmabuf;
use crate::osr::control::SlotRelease;
use crate::osr::host::input::{InputLatency, InputStamp};
use crate::osr::protocol::TextureRect;
use crate::render::{BgraImage, DisplayList};

use worker::State;

pub(in crate::osr::host) enum LayerId {
    Main,
    Overlay(Arc<str>),
}

/// An accelerated browser frame shown straight from its dma-buf.
pub(in crate::osr::host) struct DmabufFrame {
    pub(in crate::osr::host) dmabuf: Arc<Dmabuf>,
    pub(in crate::osr::host) resource_id: u64,
    pub(in crate::osr::host) format: u32,
    pub(in crate::osr::host) transparent: bool,
    pub(in crate::osr::host) source: (u32, u32, u32, u32),
    pub(in crate::osr::host) position: (i32, i32),
    pub(in crate::osr::host) destination: (i32, i32),
    pub(in crate::osr::host) damage: TextureRect,
    pub(in crate::osr::host) sequence: u64,
    pub(in crate::osr::host) release: SlotRelease,
    pub(in crate::osr::host) inputs: Vec<InputStamp>,
}

/// A software-painted browser frame uploaded via `wl_shm`.
pub(in crate::osr::host) struct SoftwareFrame {
    pub(in crate::osr::host) pixels: BgraImage,
    pub(in crate::osr::host) position: (i32, i32),
    pub(in crate::osr::host) destination: (i32, i32),
    pub(in crate::osr::host) transparent: bool,
    pub(in crate::osr::host) inputs: Vec<InputStamp>,
}

/// Events reported back from the Wayland compositor worker.
pub(in crate::osr::host) enum CompositorOutcome {
    Shown,
    DmabufFailed(String),
    Error(String),
}

enum Command {
    PresentDmabuf {
        id: LayerId,
        frame: DmabufFrame,
    },
    PresentSoftware {
        id: LayerId,
        frame: SoftwareFrame,
    },
    HideLayer(LayerId),
    StackOverlays(Vec<Arc<str>>),
    RenderChrome {
        backdrop: DisplayList,
        ui: DisplayList,
        size: (u32, u32),
        logical: (i32, i32),
        scale: f32,
        inputs: Vec<InputStamp>,
    },
    RegionsChanged,
    CommitWindow,
    ClearLayers,
}

/// Native Wayland multi-layer compositor for a single window:
/// - `parent` (`wl_shm`): backdrop, `opaque_rects`, rounded media cutouts, Sabine titlebar
/// - `main` subsurface: main page (`dmabuf` or `wl_shm` software)
/// - `overlays` subsurfaces: guests and `__sabine_popup` stacked in order
/// - `ui` subsurface (`wl_shm`): tooltips, context menus, permission prompts, JS sheets, splash
pub(in crate::osr::host) struct WaylandCompositor {
    commands: Sender<Command>,
    wake: UnixStream,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    supports_dmabuf: bool,
}

impl WaylandCompositor {
    pub(in crate::osr::host) fn start(
        window: &Window,
        transparent: bool,
        latency: Option<InputLatency>,
        report: impl Fn(CompositorOutcome) + Send + 'static,
    ) -> Result<Self, String> {
        let (Ok(RawDisplayHandle::Wayland(display)), Ok(RawWindowHandle::Wayland(surface))) = (
            window.display_handle().map(|handle| handle.as_raw()),
            window.window_handle().map(|handle| handle.as_raw()),
        ) else {
            return Err("the window has no Wayland surface".to_string());
        };
        unsafe {
            Self::connect(
                display.display.as_ptr(),
                surface.surface.as_ptr(),
                transparent,
                latency,
                report,
            )
        }
    }

    unsafe fn connect(
        display: *mut c_void,
        surface: *mut c_void,
        transparent: bool,
        latency: Option<InputLatency>,
        report: impl Fn(CompositorOutcome) + Send + 'static,
    ) -> Result<Self, String> {
        let backend = unsafe { Backend::from_foreign_display(display.cast()) };
        let connection = Connection::from_backend(backend);
        let surface_id = unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.cast()) }
            .map_err(|error| error.to_string())?;
        let parent =
            WlSurface::from_id(&connection, surface_id).map_err(|error| error.to_string())?;
        let (wake, wake_reader) = UnixStream::pair().map_err(|error| error.to_string())?;
        for socket in [&wake, &wake_reader] {
            socket
                .set_nonblocking(true)
                .map_err(|error| error.to_string())?;
        }
        let (queue, state) =
            State::connect(&connection, parent, transparent, latency, Box::new(report))?;
        let supports_dmabuf = state.supports_dmabuf();
        let (commands, receiver) = crossbeam_channel::unbounded();
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let worker = thread::Builder::new()
            .name("sabine-wayland-present".to_string())
            .spawn(move || worker::run(queue, state, receiver, wake_reader, worker_stop))
            .map_err(|error| error.to_string())?;
        Ok(Self {
            commands,
            wake,
            stop,
            worker: Some(worker),
            supports_dmabuf,
        })
    }

    pub(in crate::osr::host) fn supports_dmabuf(&self) -> bool {
        self.supports_dmabuf
    }

    pub(in crate::osr::host) fn present_dmabuf(&self, id: LayerId, frame: DmabufFrame) -> bool {
        self.send(Command::PresentDmabuf { id, frame })
    }

    pub(in crate::osr::host) fn present_software(&self, id: LayerId, frame: SoftwareFrame) -> bool {
        self.send(Command::PresentSoftware { id, frame })
    }

    pub(in crate::osr::host) fn hide_layer(&self, id: LayerId) {
        self.send(Command::HideLayer(id));
    }

    pub(in crate::osr::host) fn stack_overlays(&self, order: Vec<Arc<str>>) {
        self.send(Command::StackOverlays(order));
    }

    pub(in crate::osr::host) fn render_chrome(
        &self,
        backdrop: DisplayList,
        ui: DisplayList,
        size: (u32, u32),
        logical: (i32, i32),
        scale: f32,
        inputs: Vec<InputStamp>,
    ) -> bool {
        self.send(Command::RenderChrome {
            backdrop,
            ui,
            size,
            logical,
            scale,
            inputs,
        })
    }

    /// Applies the surface regions set since the last frame with the next
    /// one, since they are double-buffered state of the parent surface.
    pub(in crate::osr::host) fn regions_changed(&self) {
        self.send(Command::RegionsChanged);
    }

    /// Commits the window's surface now, since compositors such as mutter
    /// hand the input method a text field's caret only with that commit.
    pub(in crate::osr::host) fn commit_window(&self) {
        self.send(Command::CommitWindow);
    }

    pub(in crate::osr::host) fn clear_layers(&self) {
        self.send(Command::ClearLayers);
    }

    fn send(&self, command: Command) -> bool {
        let sent = self.commands.send(command).is_ok();
        if sent {
            let _ = (&self.wake).write(&[1]);
        }
        sent
    }
}

impl Drop for WaylandCompositor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = (&self.wake).write(&[1]);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
