use std::hash::{Hash, Hasher};
use std::sync::Arc;

use cursor_icon::CursorIcon;
use smithay_client_toolkit::dispatch2::Dispatch2;
use smithay_client_toolkit::seat::pointer::{PointerData, ThemedPointer};
use smithay_client_toolkit::shm::Shm;
use smithay_client_toolkit::shm::raw::RawPool;
use wayland_client::Proxy;
use wayland_client::protocol::wl_buffer::{self, WlBuffer};
use wayland_client::protocol::wl_shm::Format;
use wayland_client::{Connection, QueueHandle};
use wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;

use super::state::State;

/// An image in shared memory the compositor can show, uploaded once.
#[derive(Debug)]
pub(super) struct Image {
    pub buffer: WlBuffer,
    pub width: i32,
    pub height: i32,
}

impl Image {
    pub fn new(
        shm: &Shm,
        queue: &QueueHandle<State>,
        rgba: &[u8],
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        let width = i32::try_from(width).map_err(|error| error.to_string())?;
        let height = i32::try_from(height).map_err(|error| error.to_string())?;
        let stride = width * 4;
        let mut pool =
            RawPool::new((stride * height) as usize, shm).map_err(|error| error.to_string())?;
        let (pixels, _) = rgba.as_chunks::<4>();
        let (outputs, _) = pool.mmap().as_chunks_mut::<4>();
        for (&[red, green, blue, alpha], out) in pixels.iter().zip(outputs) {
            let premultiply =
                |channel: u8| ((u32::from(channel) * u32::from(alpha) + 127) / 255) as u8;
            *out = [
                premultiply(blue),
                premultiply(green),
                premultiply(red),
                alpha,
            ];
        }
        let buffer =
            pool.create_buffer(0, width, height, stride, Format::Argb8888, ShmBuffer, queue);
        Ok(Self {
            buffer,
            width,
            height,
        })
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        self.buffer.destroy();
    }
}

pub(super) struct ShmBuffer;

impl Dispatch2<WlBuffer, State> for ShmBuffer {
    fn event(
        &self,
        _: &mut State,
        _: &WlBuffer,
        _: wl_buffer::Event,
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
    }
}

#[derive(Clone, Debug)]
pub struct CustomCursor(Arc<CursorImage>);

#[derive(Debug)]
struct CursorImage {
    image: Image,
    hotspot: (i32, i32),
}

impl CustomCursor {
    pub(super) fn new(image: Image, hotspot: (u16, u16)) -> Self {
        Self(Arc::new(CursorImage {
            image,
            hotspot: (i32::from(hotspot.0), i32::from(hotspot.1)),
        }))
    }
}

impl PartialEq for CustomCursor {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for CustomCursor {}

impl Hash for CustomCursor {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.0).hash(state);
    }
}

#[derive(Clone, Debug)]
pub(super) enum Cursor {
    Named(CursorIcon),
    Custom(CustomCursor),
}

/// What each pointer keeps beside the toolkit's own data: the viewport
/// that sizes custom cursors in logical pixels.
pub(super) struct PointerExtra {
    pub viewport: Option<WpViewport>,
}

pub(super) type Pointer = ThemedPointer<PointerExtra>;

pub(super) fn apply(
    pointer: &Pointer,
    connection: &Connection,
    cursor: Option<&Cursor>,
    scale: f64,
) {
    let data = pointer.pointer().data::<PointerData<PointerExtra>>();
    let Some(serial) = data.and_then(PointerData::latest_enter_serial) else {
        return;
    };
    let viewport = data.and_then(|data| data.data().viewport.as_ref());
    match cursor {
        None => pointer.pointer().set_cursor(serial, None, 0, 0),
        Some(Cursor::Named(icon)) => {
            if let Some(viewport) = viewport {
                viewport.set_destination(-1, -1);
            }
            if pointer.set_cursor(connection, *icon).is_err() {
                log::warn!("No cursor named {icon} in the theme");
            }
        }
        Some(Cursor::Custom(cursor)) => {
            let surface = pointer.surface();
            let image = &cursor.0.image;
            let scale = match viewport {
                Some(viewport) => {
                    let size =
                        dpi::PhysicalSize::new(image.width, image.height).to_logical::<i32>(scale);
                    viewport.set_destination(size.width, size.height);
                    scale
                }
                None => {
                    let scale = scale.ceil() as i32;
                    surface.set_buffer_scale(scale);
                    f64::from(scale)
                }
            };
            surface.attach(Some(&image.buffer), 0, 0);
            surface.damage_buffer(0, 0, image.width, image.height);
            surface.commit();
            let hotspot = dpi::PhysicalPosition::new(cursor.0.hotspot.0, cursor.0.hotspot.1)
                .to_logical::<i32>(scale);
            pointer
                .pointer()
                .set_cursor(serial, Some(surface), hotspot.x, hotspot.y);
        }
    }
}
