use sabine::Damage;

const SQUARE: f64 = 0.12;
const SPEED: f64 = 0.35;
const BACKGROUND_COLOR: [u8; 3] = [0x1d, 0x22, 0x33];
const SQUARE_COLOR: [u8; 3] = [0x5c, 0xd6, 0xf2];

/// A square drifting over a plain background, drawn into buffers rect by rect.
pub(crate) struct Scene {
    pub(crate) width: u32,
    pub(crate) height: u32,
    position: (f64, f64),
    velocity: (f64, f64),
}

/// Rows of XRGB8888 pixels covering `rect` of a buffer.
pub(crate) struct Pixels<'a> {
    pub(crate) bytes: &'a mut [u8],
    pub(crate) stride: usize,
    pub(crate) rect: Damage,
}

impl Scene {
    pub(crate) fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            position: (0.2, 0.3),
            velocity: (SPEED, SPEED * 0.6),
        }
    }

    pub(crate) fn resize(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
    }

    /// Moves the square by `seconds` of drift, bouncing off the edges.
    pub(crate) fn advance(&mut self, seconds: f64) {
        self.nudge(self.velocity.0 * seconds, self.velocity.1 * seconds);
    }

    /// Moves the square by a fraction of the scene's width and height.
    pub(crate) fn nudge(&mut self, dx: f64, dy: f64) {
        let side = self.side_fraction();
        let (mut x, mut y) = (self.position.0 + dx, self.position.1 + dy);
        if !(0.0..=1.0 - side.0).contains(&x) {
            self.velocity.0 = -self.velocity.0;
            x = x.clamp(0.0, 1.0 - side.0);
        }
        if !(0.0..=1.0 - side.1).contains(&y) {
            self.velocity.1 = -self.velocity.1;
            y = y.clamp(0.0, 1.0 - side.1);
        }
        self.position = (x, y);
    }

    pub(crate) fn square(&self) -> Damage {
        let side = (f64::from(self.width.min(self.height)) * SQUARE).round() as i32;
        Damage {
            x: (self.position.0 * f64::from(self.width)).round() as i32,
            y: (self.position.1 * f64::from(self.height)).round() as i32,
            width: side,
            height: side,
        }
    }

    pub(crate) fn whole(&self) -> Damage {
        Damage {
            x: 0,
            y: 0,
            width: self.width as i32,
            height: self.height as i32,
        }
    }

    /// What covers `rect`: the background, then the part of the square in it.
    pub(crate) fn fills(&self, rect: Damage) -> Vec<(Damage, [f32; 3])> {
        let mut fills = vec![(rect, unit(BACKGROUND_COLOR))];
        if let Some(square) = intersection(rect, self.square()) {
            fills.push((square, unit(SQUARE_COLOR)));
        }
        fills
    }

    pub(crate) fn paint(&self, pixels: Pixels<'_>) {
        for (fill, color) in self.fills(pixels.rect) {
            let [red, green, blue] = color.map(|channel| (channel * 255.0) as u8);
            let x = (fill.x - pixels.rect.x) as usize;
            let y = (fill.y - pixels.rect.y) as usize;
            for row in y..y + fill.height as usize {
                let line =
                    &mut pixels.bytes[row * pixels.stride + x * 4..][..fill.width as usize * 4];
                for pixel in line.as_chunks_mut::<4>().0 {
                    *pixel = [blue, green, red, 0xff];
                }
            }
        }
    }

    fn side_fraction(&self) -> (f64, f64) {
        let side = f64::from(self.width.min(self.height)) * SQUARE;
        (
            side / f64::from(self.width.max(1)),
            side / f64::from(self.height.max(1)),
        )
    }
}

/// The smallest rectangle around both, clipped to the scene.
pub(crate) fn union(a: Damage, b: Damage, scene: &Scene) -> Damage {
    let left = a.x.min(b.x).max(0);
    let top = a.y.min(b.y).max(0);
    let right = (a.x + a.width).max(b.x + b.width).min(scene.width as i32);
    let bottom = (a.y + a.height)
        .max(b.y + b.height)
        .min(scene.height as i32);
    Damage {
        x: left,
        y: top,
        width: (right - left).max(0),
        height: (bottom - top).max(0),
    }
}

fn intersection(a: Damage, b: Damage) -> Option<Damage> {
    let left = a.x.max(b.x);
    let top = a.y.max(b.y);
    let right = (a.x + a.width).min(b.x + b.width);
    let bottom = (a.y + a.height).min(b.y + b.height);
    (right > left && bottom > top).then_some(Damage {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    })
}

fn unit(color: [u8; 3]) -> [f32; 3] {
    color.map(|channel| f32::from(channel) / 255.0)
}
