mod gpu;
mod shm;

use std::io;

use sabine::{Damage, DmabufFormat, NativeSurface, SurfaceBuffer};

use crate::scene::{Scene, union};
use gpu::{Gpu, Image, Release};

const XRGB8888: u32 = u32::from_le_bytes(*b"XR24");
const SLOTS: usize = 2;

/// Where frames live: GPU dma-bufs, or a memfd like a VM's scanout.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Memory {
    Gpu,
    Shared,
}

enum Pixels {
    Gpu(Image),
    Shared(shm::Memory),
}

struct Slot {
    pixels: Pixels,
    buffer: SurfaceBuffer,
    square: Option<Damage>,
    release: Release,
    busy: bool,
}

/// Two buffers the scene draws into in turn, each redrawing only what moved
/// since it was last shown.
pub(crate) struct Pool {
    gpu: Option<Gpu>,
    modifiers: Vec<u64>,
    slots: Vec<Slot>,
}

impl Pool {
    pub(crate) fn new(memory: Memory) -> io::Result<Self> {
        let gpu = match memory {
            Memory::Gpu => Some(Gpu::open()?),
            Memory::Shared => None,
        };
        Ok(Self {
            gpu,
            modifiers: Vec::new(),
            slots: Vec::new(),
        })
    }

    /// Takes what the desktop accepts: the layouts GBM may pick for our
    /// format, and a timeline when it waits on explicit sync points.
    pub(crate) fn accept(
        &mut self,
        surface: &NativeSurface,
        formats: &[DmabufFormat],
        explicit_sync: bool,
    ) -> io::Result<()> {
        self.modifiers = formats
            .iter()
            .filter(|format| format.format == XRGB8888)
            .map(|format| format.modifier)
            .collect();
        match &mut self.gpu {
            Some(gpu) if explicit_sync => gpu.sync_with(surface),
            _ => Ok(()),
        }
    }

    pub(crate) fn resize(&mut self, surface: &NativeSurface, scene: &Scene) -> io::Result<()> {
        self.free();
        for _ in 0..SLOTS {
            let (pixels, buffer) = match &self.gpu {
                Some(gpu) => {
                    let (image, buffer) = gpu.allocate(
                        surface,
                        XRGB8888,
                        &self.modifiers,
                        scene.width,
                        scene.height,
                    )?;
                    (Pixels::Gpu(image), buffer)
                }
                None => {
                    let (memory, buffer) =
                        shm::Memory::allocate(surface, XRGB8888, scene.width, scene.height)?;
                    (Pixels::Shared(memory), buffer)
                }
            };
            self.slots.push(Slot {
                pixels,
                buffer,
                square: None,
                release: None,
                busy: false,
            });
        }
        Ok(())
    }

    /// Brings a free buffer up to date with `scene` and shows it, with
    /// `shown` the square the desktop shows now. Returns the damage it
    /// reported, or `None` while the desktop still reads both buffers.
    pub(crate) fn present(
        &mut self,
        surface: &NativeSurface,
        scene: &Scene,
        shown: Option<Damage>,
    ) -> io::Result<Option<Damage>> {
        let Some(slot) = self.slots.iter_mut().find(|slot| !slot.busy) else {
            return Ok(None);
        };
        let square = scene.square();
        let rect = match slot.square {
            Some(old) => union(old, square, scene),
            None => scene.whole(),
        };
        let damage = match shown {
            Some(shown) => union(shown, square, scene),
            None => scene.whole(),
        };
        match (&mut slot.pixels, &mut self.gpu) {
            (Pixels::Gpu(image), Some(gpu)) => {
                gpu.wait(slot.release)?;
                gpu.fill(image, &scene.fills(rect));
                slot.release = gpu.present(surface, &slot.buffer, &[damage])?;
            }
            (Pixels::Shared(memory), _) => {
                memory.paint(scene, rect);
                surface.present(&slot.buffer, &[damage])?;
            }
            (Pixels::Gpu(_), None) => unreachable!("GPU buffers come from the GPU"),
        }
        slot.square = Some(square);
        slot.busy = true;
        Ok(Some(damage))
    }

    pub(crate) fn released(&mut self, id: u32) {
        if let Some(slot) = self.slots.iter_mut().find(|slot| slot.buffer.id() == id) {
            slot.busy = false;
        }
    }

    fn free(&mut self) {
        for slot in self.slots.drain(..) {
            if let (Pixels::Gpu(image), Some(gpu)) = (slot.pixels, &self.gpu) {
                gpu.free(image);
            }
        }
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.free();
    }
}
