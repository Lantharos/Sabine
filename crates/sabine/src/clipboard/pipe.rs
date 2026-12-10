use std::{
    fs::File,
    io::{self, Read, Write},
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    thread,
    time::{Duration, Instant},
};

const WRITE_TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) fn pipe() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut fds = [0; 2];
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) })
}

fn poll_fd(fd: &impl AsRawFd, events: i16, deadline: Instant) -> io::Result<bool> {
    loop {
        let timeout = deadline.saturating_duration_since(Instant::now());
        let mut poll = libc::pollfd {
            fd: fd.as_raw_fd(),
            events,
            revents: 0,
        };
        let ready = unsafe {
            libc::poll(
                &mut poll,
                1,
                timeout.as_millis().min(i32::MAX as u128) as i32,
            )
        };
        match ready {
            -1 => {
                let error = io::Error::last_os_error();
                if error.kind() == io::ErrorKind::Interrupted {
                    if Instant::now() >= deadline {
                        return Ok(false);
                    }
                    continue;
                }
                return Err(error);
            }
            0 => return Ok(false),
            _ => return Ok(true),
        }
    }
}

pub(crate) fn wait_readable(fd: &impl AsRawFd, deadline: Instant) -> io::Result<bool> {
    poll_fd(fd, libc::POLLIN, deadline)
}

/// Reads a non-blocking pipe to its end, giving up at `deadline` or once it
/// carries more than `limit` bytes.
pub(crate) fn read_to_end(fd: OwnedFd, deadline: Instant, limit: usize) -> io::Result<Vec<u8>> {
    let mut file = File::from(fd);
    let mut bytes = Vec::new();
    let mut chunk = [0; 64 * 1024];
    loop {
        match file.read(&mut chunk) {
            Ok(0) => return Ok(bytes),
            Ok(read) if bytes.len() + read > limit => {
                return Err(io::Error::new(
                    io::ErrorKind::FileTooLarge,
                    "the clipboard holds more than a read takes",
                ));
            }
            Ok(read) => bytes.extend_from_slice(&chunk[..read]),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                if !wait_readable(&file, deadline)? {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "the application holding the clipboard did not answer",
                    ));
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
}

/// Hands what `make` makes to a reader on another thread, so neither making
/// it nor a slow reader ever holds up the clipboard.
pub(crate) fn send<B: AsRef<[u8]>>(fd: OwnedFd, make: impl FnOnce() -> Option<B> + Send + 'static) {
    thread::spawn(move || {
        let Some(bytes) = make() else {
            return;
        };
        let mut file = File::from(fd);
        let flags = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETFL) };
        if flags >= 0 {
            let _ =
                unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) };
        }
        let deadline = Instant::now() + WRITE_TIMEOUT;
        let mut remaining = bytes.as_ref();
        while !remaining.is_empty() {
            match file.write(remaining) {
                Ok(0) => break,
                Ok(written) => remaining = &remaining[written..],
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    if !poll_fd(&file, libc::POLLOUT, deadline).unwrap_or(false) {
                        break;
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
    });
}
