use std::{
    io,
    os::{
        fd::{AsFd, AsRawFd, FromRawFd, OwnedFd},
        unix::process::CommandExt,
    },
    process::Command,
};

use super::{NativeSurface, socket};

const SOCKET_VARIABLE: &str = "SABINE_SURFACE_SOCKET";

/// The app's end of the socket it hands the window host the surfaces it
/// claims through, one connection per surface.
pub(crate) struct SurfaceClaims(OwnedFd);

impl SurfaceClaims {
    /// Gives the window host `command` starts the other end, which the caller
    /// keeps open until the host started.
    pub(crate) fn pass_to(command: &mut Command) -> io::Result<(Self, OwnedFd)> {
        let (app, host) = socket::pair()?;
        let fd = host.as_raw_fd();
        command.env(SOCKET_VARIABLE, fd.to_string());
        unsafe {
            command.pre_exec(move || {
                if libc::fcntl(fd, libc::F_SETFD, 0) != 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        Ok((Self(app), host))
    }

    pub(crate) fn claim(&self, window: u32, surface: u64) -> io::Result<NativeSurface> {
        let (app, host) = socket::pair()?;
        let mut message = window.to_le_bytes().to_vec();
        message.extend_from_slice(&surface.to_le_bytes());
        socket::send(&self.0, &message, &[host.as_fd()], true)?;
        Ok(NativeSurface::new(app))
    }
}

/// The window host's end of the socket its app passed it, taken before the
/// host starts any thread.
pub(crate) fn take_host_end() -> Option<OwnedFd> {
    let fd = std::env::var(SOCKET_VARIABLE).ok()?.parse::<i32>().ok()?;
    unsafe { std::env::remove_var(SOCKET_VARIABLE) };
    if unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } != 0 {
        return None;
    }
    Some(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// Calls `claimed` with each surface the app claims, on a thread of its own.
pub(crate) fn serve(claims: OwnedFd, claimed: impl Fn(u32, u64, OwnedFd) + Send + 'static) {
    let spawned = std::thread::Builder::new()
        .name("sabine-surface-claims".into())
        .spawn(move || {
            let mut bytes = [0_u8; 12];
            while let Ok(Some((12, mut fds))) = socket::recv(&claims, &mut bytes, true) {
                let window = u32::from_le_bytes(bytes[..4].try_into().expect("four bytes"));
                let surface = u64::from_le_bytes(bytes[4..].try_into().expect("eight bytes"));
                if let Some(fd) = fds.pop() {
                    claimed(window, surface, fd);
                }
            }
        });
    if let Err(error) = spawned {
        sabine_runtime::report_error(
            "surface",
            format!("could not serve native surfaces: {error}"),
        );
    }
}
