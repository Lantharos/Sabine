use std::time::Instant;

use sabine::{Damage, NativeSurface, SurfaceEvent};

use crate::buffers::{Memory, Pool};
use crate::scene::Scene;

const ESCAPE: u32 = 1;
const SPACE: u32 = 57;
const LEFT: u32 = 105;
const RIGHT: u32 = 106;
const UP: u32 = 103;
const DOWN: u32 = 108;
const STEP: f64 = 0.02;
const BUTTON_LEFT: u32 = 0x110;

struct Producer {
    surface: NativeSurface,
    pool: Pool,
    scene: Scene,
    shown: Option<Damage>,
    animating: bool,
    locked: bool,
    waiting: bool,
    pending: bool,
    last_frame: Option<u32>,
    frames: u32,
    damaged: u64,
    total: u64,
    counted_since: Instant,
}

/// Paints the scene whenever it changes, one frame per frame callback, and
/// nothing while the surface is hidden.
pub(crate) fn run(surface: NativeSurface, memory: Memory) {
    let pool = match Pool::new(memory) {
        Ok(pool) => pool,
        Err(error) => return eprintln!("surface: could not allocate {memory:?} buffers: {error}"),
    };
    let mut producer = Producer {
        surface,
        pool,
        scene: Scene::new(0, 0),
        shown: None,
        animating: true,
        locked: false,
        waiting: false,
        pending: false,
        last_frame: None,
        frames: 0,
        damaged: 0,
        total: 0,
        counted_since: Instant::now(),
    };
    loop {
        match producer.surface.recv() {
            SurfaceEvent::Closed => return,
            event => producer.handle(event),
        }
    }
}

impl Producer {
    fn handle(&mut self, event: SurfaceEvent) {
        match event {
            SurfaceEvent::Ready {
                formats,
                explicit_sync,
            } => {
                eprintln!(
                    "surface: ready, {} dma-buf formats, explicit sync {explicit_sync}",
                    formats.len()
                );
                if let Err(error) = self.pool.accept(&self.surface, &formats, explicit_sync) {
                    eprintln!("surface: could not set up explicit sync: {error}");
                }
            }
            SurfaceEvent::Resized { width, height, .. } => self.resize(width, height),
            SurfaceEvent::Visible(visible) => {
                eprintln!("surface: visible {visible}, {} frames so far", self.total);
                self.last_frame = None;
            }
            SurfaceEvent::Frame { time } => self.frame(time),
            SurfaceEvent::Released(buffer) => {
                self.pool.released(buffer);
                if self.pending && !self.waiting {
                    self.present();
                }
            }
            SurfaceEvent::Failed { id, message } => {
                eprintln!("surface: import {id} failed: {message}");
            }
            SurfaceEvent::PointerLock(locked) => self.locked = locked,
            SurfaceEvent::Key {
                code,
                pressed: true,
            } => self.key(code),
            SurfaceEvent::PointerButton {
                code: BUTTON_LEFT,
                pressed: true,
            } => self.toggle(),
            SurfaceEvent::PointerRelative { dx, dy } => self.nudge(
                dx / f64::from(self.scene.width.max(1)),
                dy / f64::from(self.scene.height.max(1)),
            ),
            _ => {}
        }
    }

    fn resize(&mut self, width: u32, height: u32) {
        self.scene.resize(width, height);
        if let Err(error) = self.pool.resize(&self.surface, &self.scene) {
            return eprintln!("surface: could not allocate {width}x{height}: {error}");
        }
        self.shown = None;
        self.waiting = false;
        self.present();
    }

    fn frame(&mut self, time: u32) {
        self.waiting = false;
        if self.animating {
            let elapsed = self.last_frame.map_or(0, |last| time.wrapping_sub(last));
            self.scene.advance(f64::from(elapsed) / 1000.0);
            self.last_frame = Some(time);
            self.pending = true;
        }
        if self.pending {
            self.present();
        }
    }

    fn key(&mut self, code: u32) {
        match code {
            ESCAPE if self.locked => {
                if let Err(error) = self.surface.unlock_pointer() {
                    eprintln!("surface: could not unlock the pointer: {error}");
                }
            }
            SPACE => self.toggle(),
            LEFT => self.nudge(-STEP, 0.0),
            RIGHT => self.nudge(STEP, 0.0),
            UP => self.nudge(0.0, -STEP),
            DOWN => self.nudge(0.0, STEP),
            _ => {}
        }
    }

    fn toggle(&mut self) {
        self.animating = !self.animating;
        self.last_frame = None;
        if self.animating && !self.waiting {
            self.present();
        }
    }

    fn nudge(&mut self, dx: f64, dy: f64) {
        self.scene.nudge(dx, dy);
        self.pending = true;
        if !self.waiting {
            self.present();
        }
    }

    fn present(&mut self) {
        match self.pool.present(&self.surface, &self.scene, self.shown) {
            Ok(Some(damage)) => {
                self.shown = Some(self.scene.square());
                self.waiting = true;
                self.pending = false;
                self.count(damage);
            }
            Ok(None) => self.pending = true,
            Err(error) => eprintln!("surface: could not present: {error}"),
        }
    }

    fn count(&mut self, damage: Damage) {
        self.frames += 1;
        self.total += 1;
        self.damaged += (damage.width * damage.height) as u64;
        let elapsed = self.counted_since.elapsed();
        if elapsed.as_secs() >= 1 {
            let area = u64::from(self.scene.width) * u64::from(self.scene.height);
            eprintln!(
                "surface: {} frames in {:.1}s, {:.1}% of the surface damaged per frame",
                self.frames,
                elapsed.as_secs_f64(),
                self.damaged as f64 * 100.0 / (area * u64::from(self.frames)) as f64
            );
            self.frames = 0;
            self.damaged = 0;
            self.counted_since = Instant::now();
        }
    }
}
