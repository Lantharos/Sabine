use std::{
    io,
    os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd},
    ptr::NonNull,
};

use wayland_client::{
    QueueHandle,
    protocol::{
        wl_buffer::WlBuffer,
        wl_shm::{self, WlShm},
        wl_surface::WlSurface,
    },
};

use super::worker::State;

const MAX_SLOTS: usize = 3;

struct ShmSlot {
    _fd: OwnedFd,
    ptr: NonNull<u8>,
    len: usize,
    width: u32,
    height: u32,
    format: wl_shm::Format,
    buffer: WlBuffer,
    in_use: bool,
    retired: bool,
}

// `ShmSlot` exclusively owns its `mmap` region and is only accessed from the
// Wayland worker thread after `State` is moved there.
unsafe impl Send for ShmSlot {}

impl ShmSlot {
    fn create(
        shm: &WlShm,
        handle: &QueueHandle<State>,
        width: u32,
        height: u32,
        format: wl_shm::Format,
    ) -> io::Result<Self> {
        let stride = width
            .checked_mul(4)
            .and_then(|value| i32::try_from(value).ok())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "SHM stride overflow"))?;
        let byte_len = (stride as usize)
            .checked_mul(height as usize)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "SHM size overflow"))?;
        let pool_size = i32::try_from(byte_len)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "SHM buffer too large"))?;
        let fd = unsafe { libc::memfd_create(c"sabine-shm".as_ptr(), libc::MFD_CLOEXEC) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        if unsafe { libc::ftruncate(fd.as_raw_fd(), byte_len as libc::off_t) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let mapped = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                byte_len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd.as_raw_fd(),
                0,
            )
        };
        if mapped == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let ptr = NonNull::new(mapped.cast::<u8>())
            .ok_or_else(|| io::Error::other("null mmap pointer"))?;
        let pool = shm.create_pool(fd.as_fd(), pool_size, handle, ());
        let buffer = pool.create_buffer(0, width as i32, height as i32, stride, format, handle, ());
        pool.destroy();
        Ok(Self {
            _fd: fd,
            ptr,
            len: byte_len,
            width,
            height,
            format,
            buffer,
            in_use: false,
            retired: false,
        })
    }

    fn as_mut_slice(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.ptr.as_ptr(), self.len) }
    }
}

impl Drop for ShmSlot {
    fn drop(&mut self) {
        self.buffer.destroy();
        unsafe {
            libc::munmap(self.ptr.as_ptr().cast(), self.len);
        }
    }
}

/// Multi-buffered `wl_shm` backing store for a single `WlSurface`.
#[derive(Default)]
pub(super) struct ShmSurface {
    slots: Vec<ShmSlot>,
}

impl ShmSurface {
    /// Copies `pixels` into a free `wl_shm` buffer matching `(size, format)`
    /// and attaches + damages it on `surface`. Caller commits `surface`.
    pub(super) fn attach(
        &mut self,
        shm: &WlShm,
        handle: &QueueHandle<State>,
        surface: &WlSurface,
        (width, height): (u32, u32),
        format: wl_shm::Format,
        pixels: &[u8],
    ) -> io::Result<()> {
        if width == 0 || height == 0 {
            return Ok(());
        }
        let expected = (width as usize)
            .saturating_mul(height as usize)
            .saturating_mul(4);
        if pixels.len() != expected {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "SHM pixel buffer length mismatch",
            ));
        }
        for slot in &mut self.slots {
            if slot.width != width || slot.height != height || slot.format != format {
                slot.retired = true;
            }
        }
        self.slots.retain(|slot| !slot.retired || slot.in_use);

        let index = if let Some(index) = self
            .slots
            .iter()
            .position(|slot| !slot.in_use && !slot.retired)
        {
            index
        } else if self.slots.len() < MAX_SLOTS {
            let slot = ShmSlot::create(shm, handle, width, height, format)?;
            self.slots.push(slot);
            self.slots.len() - 1
        } else if let Some(index) = self.slots.iter().position(|slot| !slot.retired) {
            index
        } else {
            let slot = ShmSlot::create(shm, handle, width, height, format)?;
            self.slots.push(slot);
            self.slots.len() - 1
        };

        let slot = &mut self.slots[index];
        slot.as_mut_slice().copy_from_slice(pixels);
        slot.in_use = true;
        surface.attach(Some(&slot.buffer), 0, 0);
        surface.damage_buffer(0, 0, width as i32, height as i32);
        Ok(())
    }

    pub(super) fn release(&mut self, released: &WlBuffer) -> bool {
        let mut matched = false;
        for slot in &mut self.slots {
            if &slot.buffer == released {
                slot.in_use = false;
                matched = true;
                break;
            }
        }
        if matched {
            self.slots.retain(|slot| !slot.retired || slot.in_use);
        }
        matched
    }

    pub(super) fn retire_all(&mut self) {
        for slot in &mut self.slots {
            slot.retired = true;
        }
        self.slots.retain(|slot| slot.in_use);
    }
}
