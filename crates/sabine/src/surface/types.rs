use std::os::fd::BorrowedFd;

use super::SurfaceTimeline;

/// A rectangle of a buffer that changed since the previous frame, in buffer
/// pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Damage {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Damage {
    /// The whole buffer, whatever its size.
    pub const ALL: Self = Self {
        x: 0,
        y: 0,
        width: i32::MAX,
        height: i32::MAX,
    };
}

/// One plane of a dma-buf, as its exporter describes it.
#[derive(Clone, Copy, Debug)]
pub struct DmabufPlane<'a> {
    pub fd: BorrowedFd<'a>,
    pub offset: u32,
    pub stride: u32,
}

/// A dma-buf to show on a native surface. `format` is a DRM fourcc and
/// `modifier` its DRM format modifier; Sabine sends the window its own copy
/// of each descriptor. `y_inverted` buffers keep their rows bottom to top,
/// as GL textures do.
#[derive(Clone, Copy, Debug)]
pub struct SurfaceDmabuf<'a> {
    pub width: u32,
    pub height: u32,
    pub format: u32,
    pub modifier: u64,
    pub y_inverted: bool,
    pub planes: &'a [DmabufPlane<'a>],
}

/// Pixels in shared memory, such as a memfd, to show on a native surface
/// without copying them. `format` is a DRM fourcc such as `XR24`.
#[derive(Clone, Copy, Debug)]
pub struct SurfaceShm<'a> {
    pub fd: BorrowedFd<'a>,
    pub offset: u32,
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub format: u32,
}

/// A point on an explicit-sync timeline.
#[derive(Clone, Copy, Debug)]
pub struct SyncPoint<'a> {
    pub timeline: &'a SurfaceTimeline,
    pub point: u64,
}

/// A dma-buf format and modifier the desktop can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DmabufFormat {
    pub format: u32,
    pub modifier: u64,
}

/// How far a scroll moved, positive toward the top and left of the content,
/// as a wheel turned away from the person scrolls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScrollDelta {
    /// Wheel notches.
    Lines { x: f64, y: f64 },
    /// Physical pixels, from touchpads and smooth-scrolling wheels.
    Pixels { x: f64, y: f64 },
}

/// What happens to a native surface, in the order it happened.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum SurfaceEvent {
    /// The first event: the dma-buf formats the desktop shows, and whether
    /// [`NativeSurface::present_synced`](super::NativeSurface::present_synced) works.
    Ready {
        formats: Vec<DmabufFormat>,
        explicit_sync: bool,
    },
    /// The surface's element changed size or the window moved to a display
    /// with another scale. `width` and `height` are physical pixels, the
    /// buffer size that shows the content sharpest.
    Resized {
        width: u32,
        height: u32,
        scale: f64,
    },
    /// Whether the surface can be seen. A hidden surface gets no
    /// [`SurfaceEvent::Frame`] until it shows again.
    Visible(bool),
    /// The desktop is ready for the next frame. `time` counts milliseconds
    /// from an unspecified start.
    Frame {
        time: u32,
    },
    /// The desktop no longer reads this buffer, by id.
    Released(u32),
    /// The desktop could not use a buffer or timeline, by id.
    Failed {
        id: u32,
        message: String,
    },
    /// Whether keys go to the surface rather than the page.
    Focus(bool),
    /// Whether the pointer is locked to the surface, sending only
    /// [`SurfaceEvent::PointerRelative`].
    PointerLock(bool),
    /// A key went down or up, by its Linux evdev code. Repeats are left out.
    Key {
        code: u32,
        pressed: bool,
    },
    /// The pointer moved over the surface, in physical pixels from its top
    /// left corner.
    PointerMotion {
        x: f64,
        y: f64,
    },
    /// The locked pointer moved, unaccelerated.
    PointerRelative {
        dx: f64,
        dy: f64,
    },
    /// A pointer button went down or up, by its Linux evdev code such as
    /// `BTN_LEFT` (0x110).
    PointerButton {
        code: u32,
        pressed: bool,
    },
    Scroll(ScrollDelta),
    /// The pointer left the surface.
    PointerLeft,
    /// The page destroyed the surface or its window closed. No events follow.
    Closed,
}
