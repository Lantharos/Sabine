use std::{
    io,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
};

use super::socket;
use super::types::{Damage, SurfaceDmabuf, SurfaceEvent, SurfaceShm, SyncPoint};
use super::wire::{Plane, Request, Sync};

struct Link {
    socket: OwnedFd,
    next_id: AtomicU32,
    buffer: Mutex<Box<[u8]>>,
}

impl Link {
    fn send(&self, request: &Request, fds: &[BorrowedFd<'_>]) -> io::Result<()> {
        socket::send(&self.socket, &request.encode(), fds, true)
    }

    fn id(&self) -> u32 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }
}

/// A surface beneath a page element that the app fills with frames, made by
/// the page's `NativeSurface` and claimed with
/// [`SabineProcessHandle::native_surface`](crate::SabineProcessHandle::native_surface).
///
/// Show a frame by importing a buffer once and presenting it, then present
/// the next frame after [`SurfaceEvent::Frame`]. Clones share the surface.
#[derive(Clone)]
pub struct NativeSurface {
    link: Arc<Link>,
}

/// A buffer the window imported for a [`NativeSurface`], which it forgets
/// once dropped and no longer shown.
pub struct SurfaceBuffer {
    id: u32,
    link: Arc<Link>,
}

/// An explicit-sync timeline, a DRM syncobj, imported for a [`NativeSurface`].
pub struct SurfaceTimeline {
    id: u32,
    link: Arc<Link>,
}

impl NativeSurface {
    pub(crate) fn new(socket: OwnedFd) -> Self {
        Self {
            link: Arc::new(Link {
                socket,
                next_id: AtomicU32::new(1),
                buffer: Mutex::new(vec![0; socket::MAX_MESSAGE].into_boxed_slice()),
            }),
        }
    }

    pub fn import_dmabuf(&self, dmabuf: SurfaceDmabuf<'_>) -> io::Result<SurfaceBuffer> {
        let id = self.link.id();
        let planes = dmabuf
            .planes
            .iter()
            .map(|plane| Plane {
                offset: plane.offset,
                stride: plane.stride,
            })
            .collect();
        let fds = dmabuf
            .planes
            .iter()
            .map(|plane| plane.fd)
            .collect::<Vec<_>>();
        self.link.send(
            &Request::Dmabuf {
                buffer: id,
                width: dmabuf.width,
                height: dmabuf.height,
                format: dmabuf.format,
                modifier: dmabuf.modifier,
                y_inverted: dmabuf.y_inverted,
                planes,
            },
            &fds,
        )?;
        Ok(self.buffer(id))
    }

    pub fn import_shm(&self, shm: SurfaceShm<'_>) -> io::Result<SurfaceBuffer> {
        let id = self.link.id();
        self.link.send(
            &Request::Shm {
                buffer: id,
                offset: shm.offset,
                width: shm.width,
                height: shm.height,
                stride: shm.stride,
                format: shm.format,
            },
            &[shm.fd],
        )?;
        Ok(self.buffer(id))
    }

    /// Imports a DRM syncobj timeline for [`Self::present_synced`].
    pub fn import_timeline(&self, syncobj: BorrowedFd<'_>) -> io::Result<SurfaceTimeline> {
        let id = self.link.id();
        self.link.send(&Request::Timeline(id), &[syncobj])?;
        Ok(SurfaceTimeline {
            id,
            link: Arc::clone(&self.link),
        })
    }

    /// Shows `buffer`, telling the desktop which parts changed since the
    /// previous frame. Dma-bufs are read once their implicit fences signal.
    pub fn present(&self, buffer: &SurfaceBuffer, damage: &[Damage]) -> io::Result<()> {
        self.send_present(buffer, damage, None)
    }

    /// Shows a dma-buf once `acquire` signals; the desktop signals `release`
    /// when it no longer reads it.
    pub fn present_synced(
        &self,
        buffer: &SurfaceBuffer,
        damage: &[Damage],
        acquire: SyncPoint<'_>,
        release: SyncPoint<'_>,
    ) -> io::Result<()> {
        let sync = Sync {
            acquire: (acquire.timeline.id, acquire.point),
            release: (release.timeline.id, release.point),
        };
        self.send_present(buffer, damage, Some(sync))
    }

    /// Gives keys back to the page, as when the person presses the app's
    /// release shortcut.
    pub fn release_focus(&self) -> io::Result<()> {
        self.link.send(&Request::Blur, &[])
    }

    pub fn unlock_pointer(&self) -> io::Result<()> {
        self.link.send(&Request::UnlockPointer, &[])
    }

    /// Waits for the next event; [`SurfaceEvent::Closed`] once the surface is
    /// gone.
    pub fn recv(&self) -> SurfaceEvent {
        self.receive(true).unwrap_or(SurfaceEvent::Closed)
    }

    /// The next event if one is waiting, for apps that wait on
    /// [`AsFd::as_fd`] becoming readable in their own loop.
    pub fn try_recv(&self) -> Option<SurfaceEvent> {
        self.receive(false)
    }

    fn receive(&self, wait: bool) -> Option<SurfaceEvent> {
        let mut buffer = crate::lock(&self.link.buffer);
        match socket::recv(&self.link.socket, &mut buffer, wait) {
            Ok(Some((len, _))) => SurfaceEvent::decode(&buffer[..len]).ok(),
            Ok(None) => Some(SurfaceEvent::Closed),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => None,
            Err(_) => Some(SurfaceEvent::Closed),
        }
    }

    fn send_present(
        &self,
        buffer: &SurfaceBuffer,
        damage: &[Damage],
        sync: Option<Sync>,
    ) -> io::Result<()> {
        self.link.send(
            &Request::Present {
                buffer: buffer.id,
                damage: damage.to_vec(),
                sync,
            },
            &[],
        )
    }

    fn buffer(&self, id: u32) -> SurfaceBuffer {
        SurfaceBuffer {
            id,
            link: Arc::clone(&self.link),
        }
    }
}

impl AsFd for NativeSurface {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.link.socket.as_fd()
    }
}

impl SurfaceBuffer {
    /// The id [`SurfaceEvent::Released`] and [`SurfaceEvent::Failed`] name.
    pub fn id(&self) -> u32 {
        self.id
    }
}

impl Drop for SurfaceBuffer {
    fn drop(&mut self) {
        let _ = self.link.send(&Request::Forget(self.id), &[]);
    }
}

impl SurfaceTimeline {
    /// The id [`SurfaceEvent::Failed`] names.
    pub fn id(&self) -> u32 {
        self.id
    }
}

impl std::fmt::Debug for SurfaceTimeline {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_tuple("SurfaceTimeline")
            .field(&self.id)
            .finish()
    }
}

impl Drop for SurfaceTimeline {
    fn drop(&mut self) {
        let _ = self.link.send(&Request::ForgetTimeline(self.id), &[]);
    }
}
