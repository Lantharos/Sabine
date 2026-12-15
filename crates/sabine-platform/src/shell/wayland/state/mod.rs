mod handlers;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use smithay_client_toolkit::activation::ActivationState;
use smithay_client_toolkit::compositor::CompositorState;
use smithay_client_toolkit::data_device_manager::DataDeviceManagerState;
use smithay_client_toolkit::output::OutputState;
use smithay_client_toolkit::reexports::calloop::LoopHandle;
use smithay_client_toolkit::reexports::calloop::ping::Ping;
use smithay_client_toolkit::registry::RegistryState;
use smithay_client_toolkit::seat::pointer_constraints::PointerConstraintsState;
use smithay_client_toolkit::seat::relative_pointer::RelativePointerState;
use smithay_client_toolkit::seat::{SeatHandler, SeatState};
use smithay_client_toolkit::shell::wlr_layer::LayerShell;
use smithay_client_toolkit::shell::xdg::XdgShell;
use smithay_client_toolkit::shm::Shm;
use smithay_client_toolkit::subcompositor::SubcompositorState;
use wayland_client::backend::ObjectId;
use wayland_client::globals::GlobalList;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Proxy, QueueHandle};

use crate::shell::{DeviceEvent, WindowEvent, WindowId};

use super::dnd::Dnd;
use super::protocols::Protocols;
use super::seat::Seat;
use super::window::WindowShared;

pub(super) enum Event {
    Window(WindowId, WindowEvent),
    Device(DeviceEvent),
}

/// What the compositor changed about a window since the app last heard.
#[derive(Default)]
pub(super) struct Update {
    pub resized: bool,
    pub scale_changed: bool,
    pub close: bool,
    pub occluded: Option<bool>,
}

/// The parts of a connection windows keep to act on their own.
pub(super) struct Context {
    pub connection: Connection,
    pub queue: QueueHandle<State>,
    pub compositor: Arc<CompositorState>,
    pub activation: Option<ActivationState>,
    pub constraints: PointerConstraintsState,
    pub waker: Ping,
    pub events: Mutex<Vec<Event>>,
}

impl Context {
    /// Queues an event from outside a dispatch, such as from a window's
    /// own method.
    pub fn push(&self, id: WindowId, event: WindowEvent) {
        self.events.lock().unwrap().push(Event::Window(id, event));
        self.waker.ping();
    }
}

pub(super) struct State {
    pub registry: RegistryState,
    pub globals: GlobalList,
    pub outputs: OutputState,
    pub subcompositor: Option<Arc<SubcompositorState>>,
    pub seat_state: SeatState,
    pub shm: Shm,
    pub xdg: XdgShell,
    pub layer_shell: Option<LayerShell>,
    pub data_devices: Option<DataDeviceManagerState>,
    pub relative_pointers: RelativePointerState,
    pub protocols: Protocols,
    pub context: Arc<Context>,
    pub windows: HashMap<WindowId, Arc<WindowShared>>,
    pub surfaces: HashMap<ObjectId, WindowId>,
    pub seats: HashMap<ObjectId, Seat>,
    pub dnd: Dnd,
    pub events: Vec<Event>,
    pub updates: Vec<(WindowId, Update)>,
    pub loop_handle: LoopHandle<'static, State>,
    pub woken: bool,
}

impl State {
    pub fn new(
        connection: &Connection,
        globals: GlobalList,
        queue: &QueueHandle<State>,
        loop_handle: LoopHandle<'static, State>,
        waker: Ping,
    ) -> Result<Self, String> {
        let compositor =
            CompositorState::bind(&globals, queue).map_err(|error| error.to_string())?;
        let subcompositor =
            SubcompositorState::bind(compositor.wl_compositor().clone(), &globals, queue)
                .ok()
                .map(Arc::new);
        let shm = Shm::bind(&globals, queue).map_err(|error| error.to_string())?;
        let context = Arc::new(Context {
            connection: connection.clone(),
            queue: queue.clone(),
            compositor: Arc::new(compositor),
            activation: ActivationState::bind(&globals, queue).ok(),
            constraints: PointerConstraintsState::bind(&globals, queue),
            waker,
            events: Mutex::default(),
        });
        let mut state = Self {
            registry: RegistryState::new(&globals),
            outputs: OutputState::new(&globals, queue),
            subcompositor,
            seat_state: SeatState::new(&globals, queue),
            xdg: XdgShell::bind(&globals, queue).map_err(|error| error.to_string())?,
            layer_shell: None,
            data_devices: DataDeviceManagerState::bind(&globals, queue).ok(),
            relative_pointers: RelativePointerState::bind(&globals, queue),
            protocols: Protocols::bind(&globals, queue),
            shm,
            globals,
            context,
            windows: HashMap::new(),
            surfaces: HashMap::new(),
            seats: HashMap::new(),
            dnd: Dnd::default(),
            events: Vec::new(),
            updates: Vec::new(),
            loop_handle,
            woken: false,
        };
        for seat in state.seat_state.seats().collect::<Vec<_>>() {
            state.new_seat(connection, queue, seat);
        }
        Ok(state)
    }

    /// The window a surface belongs to: its own surface, or one of the
    /// subsurfaces of its frame.
    pub fn window_id(&self, surface: &WlSurface) -> Option<WindowId> {
        self.surfaces.get(&surface.id()).copied()
    }

    pub fn window(&self, id: WindowId) -> Option<MutexGuard<'_, super::window::WindowState>> {
        self.windows
            .get(&id)
            .map(|window| window.state.lock().unwrap())
    }

    pub fn scale_factor(&self, id: WindowId) -> Option<f64> {
        self.window(id).map(|window| window.scale)
    }

    pub fn push(&mut self, id: WindowId, event: WindowEvent) {
        self.events.push(Event::Window(id, event));
    }

    pub fn update(&mut self, id: WindowId) -> &mut Update {
        let index = match self.updates.iter().position(|(window, _)| *window == id) {
            Some(index) => index,
            None => {
                self.updates.push((id, Update::default()));
                self.updates.len() - 1
            }
        };
        &mut self.updates[index].1
    }

    pub fn forget_window(&mut self, id: WindowId) {
        self.windows.remove(&id);
        self.surfaces.retain(|_, window| *window != id);
        for seat in self.seats.values_mut() {
            seat.forget_window(id);
        }
        self.dnd.forget_window(id);
    }
}
