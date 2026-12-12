use std::{
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::net::UnixStream,
    },
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
};

use crossbeam_channel::{Receiver, Sender};
use wayland_backend::client::WaylandError;
use wayland_client::{Connection, EventQueue};

use super::Notices;
use super::present::{Placed, Presenter};
use crate::media::beneath::Target;
use crate::surface::socket;
use crate::surface::wire::Request;

pub(super) enum Command {
    Place(Option<Placed>),
    Visible(bool),
}

#[derive(PartialEq)]
enum Ended {
    Stopped,
    Gone,
}

/// The thread that shows one app's frames on its surface, woken by the app,
/// the compositor and the window, and asleep otherwise.
pub(super) struct Worker {
    commands: Sender<Command>,
    wake: UnixStream,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    pub(super) fn spawn(
        connection: Connection,
        target: Target,
        app: Arc<OwnedFd>,
        notices: Notices,
        visible: bool,
        placed: Option<Placed>,
    ) -> io::Result<Self> {
        let (wake, mut woken) = UnixStream::pair()?;
        wake.set_nonblocking(true)?;
        woken.set_nonblocking(true)?;
        let (commands, received) = crossbeam_channel::unbounded();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let thread = std::thread::Builder::new()
            .name("sabine-native-surface".into())
            .spawn(move || {
                let connected =
                    Presenter::connect(&connection, &target, app, notices.clone(), visible, placed);
                let ended = match connected {
                    Ok((queue, presenter)) => run(queue, presenter, received, &mut woken, &stopped),
                    Err(error) => {
                        sabine_runtime::report_error("surface", error);
                        Ended::Gone
                    }
                };
                if ended == Ended::Gone && !stopped.load(Ordering::Acquire) {
                    notices.send(super::Notice::Gone);
                    wait_for_stop(&mut woken, &stopped);
                }
                drop(target);
            })?;
        Ok(Self {
            commands,
            wake,
            stop,
            thread: Some(thread),
        })
    }

    pub(super) fn send(&self, command: Command) {
        if self.commands.send(command).is_ok() {
            let _ = (&self.wake).write(&[1]);
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = (&self.wake).write(&[1]);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Serves the app until the window stops the thread or the app or display
/// goes away.
fn run(
    mut queue: EventQueue<Presenter>,
    mut presenter: Presenter,
    commands: Receiver<Command>,
    woken: &mut UnixStream,
    stop: &AtomicBool,
) -> Ended {
    let mut message = vec![0_u8; socket::MAX_MESSAGE].into_boxed_slice();
    let ended = loop {
        if queue.dispatch_pending(&mut presenter).is_err() {
            break Ended::Gone;
        }
        let _ = queue.flush();
        let Some(guard) = queue.prepare_read() else {
            continue;
        };
        let fds = [
            guard.connection_fd().as_raw_fd(),
            presenter.app_fd(),
            woken.as_raw_fd(),
        ];
        let [display, app, wake] = wait(fds);
        if display {
            match guard.read() {
                Ok(_) => {}
                Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(_) => break Ended::Gone,
            }
        } else {
            drop(guard);
        }
        if wake {
            drain(woken);
            if stop.load(Ordering::Acquire) {
                break Ended::Stopped;
            }
            for command in commands.try_iter() {
                match command {
                    Command::Place(placed) => presenter.place(placed),
                    Command::Visible(visible) => presenter.set_visible(visible),
                }
            }
        }
        if app && !serve_app(&mut presenter, &mut message) {
            break Ended::Gone;
        }
    };
    presenter.clear();
    let _ = queue.flush();
    ended
}

/// Keeps the surface until the window, having destroyed its subsurface,
/// stops the thread: a surface destroyed first takes the subsurface with it,
/// and the window's later destroy of it would end the whole connection.
fn wait_for_stop(woken: &mut UnixStream, stop: &AtomicBool) {
    while !stop.load(Ordering::Acquire) {
        let mut polled = libc::pollfd {
            fd: woken.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        unsafe { libc::poll(&mut polled, 1, -1) };
        drain(woken);
    }
}

fn drain(woken: &mut UnixStream) {
    let mut drained = [0; 64];
    while matches!(woken.read(&mut drained), Ok(read) if read > 0) {}
}

/// Handles everything the app sent, returning false once it is gone.
fn serve_app(presenter: &mut Presenter, message: &mut [u8]) -> bool {
    loop {
        match socket::recv(&presenter.app_fd(), message, false) {
            Ok(Some((len, fds))) => {
                if let Ok(request) = Request::decode(&message[..len]) {
                    presenter.request(request, fds);
                }
            }
            Ok(None) => return false,
            Err(error) => return error.kind() == io::ErrorKind::WouldBlock,
        }
    }
}

fn wait(fds: [i32; 3]) -> [bool; 3] {
    let mut polled = fds.map(|fd| libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    });
    if unsafe { libc::poll(polled.as_mut_ptr(), 3, -1) } < 0 {
        return [false; 3];
    }
    polled.map(|fd| fd.revents != 0)
}
