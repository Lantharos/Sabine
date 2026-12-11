use std::{
    io,
    os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd},
    ptr::NonNull,
};

use sabine::{Damage, NativeSurface, SurfaceBuffer, SurfaceShm};

use crate::scene::{Pixels, Scene};

/// A memfd the app paints into and the desktop reads without a copy.
pub(crate) struct Memory {
    _fd: OwnedFd,
    pixels: NonNull<u8>,
    len: usize,
    stride: usize,
}

unsafe impl Send for Memory {}

impl Memory {
    pub(crate) fn allocate(
        surface: &NativeSurface,
        format: u32,
        width: u32,
        height: u32,
    ) -> io::Result<(Self, SurfaceBuffer)> {
        let stride = width as usize * 4;
        let len = stride * height as usize;
        let fd = unsafe { libc::memfd_create(c"sabine-surface".as_ptr(), libc::MFD_CLOEXEC) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        if unsafe { libc::ftruncate(fd.as_raw_fd(), len as libc::off_t) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let mapped = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd.as_raw_fd(),
                0,
            )
        };
        if mapped == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let buffer = surface.import_shm(SurfaceShm {
            fd: fd.as_fd(),
            offset: 0,
            width,
            height,
            stride: stride as u32,
            format,
        })?;
        let memory = Self {
            _fd: fd,
            pixels: NonNull::new(mapped.cast()).expect("mmap never maps address zero"),
            len,
            stride,
        };
        Ok((memory, buffer))
    }

    pub(crate) fn paint(&mut self, scene: &Scene, rect: Damage) {
        let start = rect.y as usize * self.stride + rect.x as usize * 4;
        let bytes = unsafe { std::slice::from_raw_parts_mut(self.pixels.as_ptr(), self.len) };
        scene.paint(Pixels {
            bytes: &mut bytes[start..],
            stride: self.stride,
            rect,
        });
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        unsafe { libc::munmap(self.pixels.as_ptr().cast(), self.len) };
    }
}
