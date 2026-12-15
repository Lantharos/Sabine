use std::time::Duration;

use smithay_client_toolkit::reexports::calloop::ping::Ping;
use smithay_client_toolkit::reexports::calloop::{LoopHandle, RegistrationToken};
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use wayland_client::globals::registry_queue_init;
use wayland_client::{Connection, EventQueue};

use super::super::state::State;

type Dispatcher =
    smithay_client_toolkit::reexports::calloop::Dispatcher<'static, WaylandSource<State>, State>;

/// The compositor connection's place in the event loop.
pub(super) struct Wayland {
    dispatcher: Dispatcher,
    token: RegistrationToken,
}

impl Wayland {
    pub fn connect(
        connection: Connection,
        handle: &LoopHandle<'static, State>,
        waker: Ping,
    ) -> Result<(Self, State), String> {
        let (globals, mut queue) =
            registry_queue_init::<State>(&connection).map_err(|error| error.to_string())?;
        let mut state = State::new(&connection, globals, &queue.handle(), handle.clone(), waker)?;
        queue
            .roundtrip(&mut state)
            .map_err(|error| error.to_string())?;
        let dispatcher = Dispatcher::new(
            WaylandSource::new(connection, queue),
            |_, queue, state: &mut State| queue.dispatch_pending(state),
        );
        let token = handle
            .register_dispatcher(dispatcher.clone())
            .map_err(|error| error.to_string())?;
        Ok((Self { dispatcher, token }, state))
    }

    /// Waits for the compositor to answer what was asked of it, outside
    /// the loop's own dispatching.
    pub fn with_queue<R>(&self, run: impl FnOnce(&mut EventQueue<State>) -> R) -> R {
        run(self.dispatcher.as_source_mut().queue())
    }

    pub fn remove(self, handle: &LoopHandle<'static, State>) {
        handle.remove(self.token);
    }
}

/// Connects to the compositor that takes over the display, waiting for it
/// while the old one finishes going away.
pub(super) fn connect_again(
    handle: &LoopHandle<'static, State>,
    waker: &Ping,
) -> Result<(Wayland, State), String> {
    const ATTEMPTS: u32 = 100;
    const PAUSE: Duration = Duration::from_millis(100);
    let mut attempt = 0;
    loop {
        let connected = Connection::connect_to_env()
            .map_err(|error| error.to_string())
            .and_then(|connection| Wayland::connect(connection, handle, waker.clone()));
        match connected {
            Ok(connected) => return Ok(connected),
            Err(error) if attempt < ATTEMPTS => {
                log::debug!("Waiting for the compositor: {error}");
                attempt += 1;
                std::thread::sleep(PAUSE);
            }
            Err(error) => return Err(error),
        }
    }
}
