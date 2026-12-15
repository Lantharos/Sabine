mod active;
mod connection;

use std::io::ErrorKind;
use std::time::{Duration, Instant};

use smithay_client_toolkit::reexports::calloop::ping::{Ping, make_ping};
use wayland_client::Connection;
use wayland_client::backend::WaylandError;

use crate::shell::{App, WindowEvent};

use super::state::{Event, State};
use connection::{Wayland, connect_again};

pub use active::ActiveEventLoop;

pub struct EventLoop {
    calloop: smithay_client_toolkit::reexports::calloop::EventLoop<'static, State>,
    active: ActiveEventLoop,
}

impl EventLoop {
    /// `accessory` keeps a macOS app out of the Dock and the app switcher.
    pub fn new(_accessory: bool) -> Result<Self, String> {
        let calloop = smithay_client_toolkit::reexports::calloop::EventLoop::try_new()
            .map_err(|error| error.to_string())?;
        let handle = calloop.handle();
        let (proxy, proxy_source) = make_ping().map_err(|error| error.to_string())?;
        handle
            .insert_source(proxy_source, |_, _, state: &mut State| state.woken = true)
            .map_err(|error| error.to_string())?;
        let (waker, waker_source) = make_ping().map_err(|error| error.to_string())?;
        handle
            .insert_source(waker_source, |_, _, _| {})
            .map_err(|error| error.to_string())?;
        let connection = Connection::connect_to_env().map_err(|error| error.to_string())?;
        let (wayland, state) = Wayland::connect(connection, &handle, waker.clone())?;
        Ok(Self {
            calloop,
            active: ActiveEventLoop::new(state, wayland, proxy, waker),
        })
    }

    pub fn create_proxy(&self) -> EventLoopProxy {
        self.active.create_proxy()
    }

    /// Runs `app` until it exits the loop. The loop can run again after.
    pub fn run(&mut self, app: &mut impl App) -> Result<(), String> {
        self.active.reset_exit();
        app.resumed(&self.active);
        loop {
            self.deliver(app);
            if self.active.exiting() {
                return Ok(());
            }
            let wake = app.about_to_wait(&self.active);
            if self.active.exiting() {
                return Ok(());
            }
            let timeout = if self.active.has_pending() {
                Some(Duration::ZERO)
            } else {
                wake.map(|at| at.saturating_duration_since(Instant::now()))
            };
            if self.poll(timeout).is_err() {
                self.reconnect(app)?;
            }
        }
    }

    fn poll(&mut self, timeout: Option<Duration>) -> Result<(), ()> {
        match self.active.connection().flush() {
            Err(WaylandError::Io(error)) if error.kind() == ErrorKind::WouldBlock => {}
            Err(_) => return Err(()),
            Ok(()) => {}
        }
        self.calloop
            .dispatch(timeout, &mut self.active.state.borrow_mut())
            .map_err(|error| log::debug!("Lost the compositor: {error}"))
    }

    /// Picks up again after the compositor went away, unless it closed the
    /// connection over a protocol error.
    fn reconnect(&mut self, app: &mut impl App) -> Result<(), String> {
        if let Some(error) = self.active.connection().protocol_error() {
            return Err(format!("the compositor closed the connection: {error}"));
        }
        app.suspended(&self.active);
        let connection = connect_again()?;
        self.active.replace(connection, &self.calloop.handle())?;
        app.resumed(&self.active);
        Ok(())
    }

    fn deliver(&mut self, app: &mut impl App) {
        let active = &self.active;
        if std::mem::take(&mut active.state.borrow_mut().woken) {
            app.woken(active);
        }
        for id in active.close_dropped_windows() {
            app.window_event(active, id, WindowEvent::Destroyed);
        }
        for (id, event) in active.take_updates() {
            app.window_event(active, id, event);
        }
        for event in active.take_events() {
            match event {
                Event::Window(id, event) => app.window_event(active, id, event),
                Event::Device(event) => app.device_event(active, event),
            }
        }
        active.state.borrow_mut().settle_drops();
        for id in active.take_redraws() {
            app.window_event(active, id, WindowEvent::RedrawRequested);
        }
    }
}

/// Wakes the event loop from any thread.
#[derive(Clone, Debug)]
pub struct EventLoopProxy(Ping);

impl EventLoopProxy {
    pub fn wake_up(&self) {
        self.0.ping();
    }
}
