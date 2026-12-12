mod egl;
mod gbm;
mod syncobj;

use std::{io, os::fd::AsFd};

use libloading::Library;
use sabine::{
    Damage, DmabufPlane, NativeSurface, SurfaceBuffer, SurfaceDmabuf, SurfaceTimeline, SyncPoint,
};

use egl::{Egl, Target};
use gbm::{Bo, Gbm};
use syncobj::Timeline;

/// Renders with OpenGL ES into GBM dma-bufs, and tells the desktop when each
/// frame is done through a syncobj timeline where it takes one.
pub(crate) struct Gpu {
    sync: Option<(Timeline, SurfaceTimeline)>,
    point: u64,
    egl: Egl,
    gbm: Gbm,
}

/// A dma-buf and the framebuffer that draws into it.
pub(crate) struct Image {
    bo: Bo,
    target: Target,
}

/// Where a frame's release point is, to wait on before drawing into its
/// buffer again.
pub(crate) type Release = Option<u64>;

impl Gpu {
    pub(crate) fn open() -> io::Result<Self> {
        let gbm = Gbm::open()?;
        let egl = Egl::open(gbm.device())?;
        Ok(Self {
            sync: None,
            point: 0,
            egl,
            gbm,
        })
    }

    /// Starts telling the desktop about finished frames with a timeline.
    pub(crate) fn sync_with(&mut self, surface: &NativeSurface) -> io::Result<()> {
        let timeline = Timeline::new(self.gbm.node())?;
        let imported = surface.import_timeline(timeline.export()?.as_fd())?;
        self.sync = Some((timeline, imported));
        Ok(())
    }

    pub(crate) fn allocate(
        &self,
        surface: &NativeSurface,
        format: u32,
        modifiers: &[u64],
        width: u32,
        height: u32,
    ) -> io::Result<(Image, SurfaceBuffer)> {
        let bo = self.gbm.allocate(format, modifiers, width, height)?;
        let target = match self.egl.target(&bo, format) {
            Ok(target) => target,
            Err(error) => {
                self.gbm.free(bo);
                return Err(error);
            }
        };
        let image = Image { bo, target };
        let plane = DmabufPlane {
            fd: image.bo.fd.as_fd(),
            offset: 0,
            stride: image.bo.stride,
        };
        let imported = surface.import_dmabuf(SurfaceDmabuf {
            width,
            height,
            format,
            modifier: image.bo.modifier,
            y_inverted: false,
            planes: &[plane],
        });
        match imported {
            Ok(buffer) => Ok((image, buffer)),
            Err(error) => {
                self.free(image);
                Err(error)
            }
        }
    }

    pub(crate) fn wait(&self, release: Release) -> io::Result<()> {
        match (release, &self.sync) {
            (Some(point), Some((timeline, _))) => timeline.wait(point),
            _ => Ok(()),
        }
    }

    pub(crate) fn fill(&self, image: &Image, rects: &[(Damage, [f32; 3])]) {
        self.egl.fill(&image.target, rects);
    }

    /// Shows what was drawn into `buffer` once the GPU finishes it, and
    /// returns where its release point is.
    pub(crate) fn present(
        &mut self,
        surface: &NativeSurface,
        buffer: &SurfaceBuffer,
        damage: &[Damage],
    ) -> io::Result<Release> {
        let Some((timeline, imported)) = &self.sync else {
            self.egl.finish();
            surface.present(buffer, damage)?;
            return Ok(None);
        };
        let acquire = self.point + 1;
        let release = self.point + 2;
        self.point = release;
        timeline.signal_with(acquire, self.egl.fence()?)?;
        surface.present_synced(
            buffer,
            damage,
            SyncPoint {
                timeline: imported,
                point: acquire,
            },
            SyncPoint {
                timeline: imported,
                point: release,
            },
        )?;
        Ok(Some(release))
    }

    pub(crate) fn free(&self, image: Image) {
        self.egl.free(image.target);
        self.gbm.free(image.bo);
    }
}

fn symbol<T: Copy>(library: &Library, name: &[u8]) -> io::Result<T> {
    unsafe { library.get::<T>(name) }
        .map(|symbol| *symbol)
        .map_err(io::Error::other)
}
