use std::{
    io,
    os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
};

const fn ioctl_rw(nr: u64, size: usize) -> u64 {
    (3 << 30) | ((size as u64) << 16) | ((b'd' as u64) << 8) | nr
}

#[repr(C)]
struct Create {
    handle: u32,
    flags: u32,
}

#[repr(C)]
struct Destroy {
    handle: u32,
    pad: u32,
}

#[repr(C)]
struct Handle {
    handle: u32,
    flags: u32,
    fd: i32,
    pad: u32,
}

#[repr(C)]
struct Transfer {
    src_handle: u32,
    dst_handle: u32,
    src_point: u64,
    dst_point: u64,
    flags: u32,
    pad: u32,
}

#[repr(C)]
struct TimelineWait {
    handles: u64,
    points: u64,
    timeout_nsec: i64,
    count_handles: u32,
    flags: u32,
    first_signaled: u32,
    pad: u32,
}

const CREATE: u64 = ioctl_rw(0xbf, size_of::<Create>());
const DESTROY: u64 = ioctl_rw(0xc0, size_of::<Destroy>());
const HANDLE_TO_FD: u64 = ioctl_rw(0xc1, size_of::<Handle>());
const FD_TO_HANDLE: u64 = ioctl_rw(0xc2, size_of::<Handle>());
const TIMELINE_WAIT: u64 = ioctl_rw(0xca, size_of::<TimelineWait>());
const TRANSFER: u64 = ioctl_rw(0xcc, size_of::<Transfer>());
const IMPORT_SYNC_FILE: u32 = 1;
const WAIT_FOR_SUBMIT: u32 = 2;

/// A DRM syncobj timeline on the render node, the kind the desktop waits on
/// before showing a buffer and signals once it is done with one.
pub(crate) struct Timeline {
    node: OwnedFd,
    timeline: u32,
    staging: u32,
}

impl Timeline {
    pub(crate) fn new(node: BorrowedFd<'_>) -> io::Result<Self> {
        let node = node.try_clone_to_owned()?;
        let timeline = create(node.as_fd())?;
        let staging = create(node.as_fd()).inspect_err(|_| destroy(node.as_fd(), timeline))?;
        Ok(Self {
            node,
            timeline,
            staging,
        })
    }

    pub(crate) fn export(&self) -> io::Result<OwnedFd> {
        let mut handle = Handle {
            handle: self.timeline,
            flags: 0,
            fd: -1,
            pad: 0,
        };
        ioctl(self.node.as_fd(), HANDLE_TO_FD, &mut handle)?;
        Ok(unsafe { OwnedFd::from_raw_fd(handle.fd) })
    }

    /// Makes `point` signal when `fence`, a sync file, does.
    pub(crate) fn signal_with(&self, point: u64, fence: OwnedFd) -> io::Result<()> {
        let mut import = Handle {
            handle: self.staging,
            flags: IMPORT_SYNC_FILE,
            fd: fence.as_raw_fd(),
            pad: 0,
        };
        ioctl(self.node.as_fd(), FD_TO_HANDLE, &mut import)?;
        let mut transfer = Transfer {
            src_handle: self.staging,
            dst_handle: self.timeline,
            src_point: 0,
            dst_point: point,
            flags: 0,
            pad: 0,
        };
        ioctl(self.node.as_fd(), TRANSFER, &mut transfer)
    }

    /// Blocks until `point` signals.
    pub(crate) fn wait(&self, point: u64) -> io::Result<()> {
        let mut wait = TimelineWait {
            handles: (&raw const self.timeline) as u64,
            points: (&raw const point) as u64,
            timeout_nsec: i64::MAX,
            count_handles: 1,
            flags: WAIT_FOR_SUBMIT,
            first_signaled: 0,
            pad: 0,
        };
        ioctl(self.node.as_fd(), TIMELINE_WAIT, &mut wait)
    }
}

impl Drop for Timeline {
    fn drop(&mut self) {
        destroy(self.node.as_fd(), self.timeline);
        destroy(self.node.as_fd(), self.staging);
    }
}

fn create(node: BorrowedFd<'_>) -> io::Result<u32> {
    let mut create = Create {
        handle: 0,
        flags: 0,
    };
    ioctl(node, CREATE, &mut create)?;
    Ok(create.handle)
}

fn destroy(node: BorrowedFd<'_>, handle: u32) {
    let mut destroy = Destroy { handle, pad: 0 };
    let _ = ioctl(node, DESTROY, &mut destroy);
}

fn ioctl<T>(node: BorrowedFd<'_>, request: u64, argument: &mut T) -> io::Result<()> {
    if unsafe { libc::ioctl(node.as_raw_fd(), request, std::ptr::from_mut(argument)) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
