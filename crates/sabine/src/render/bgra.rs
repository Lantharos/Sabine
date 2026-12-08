use crate::render::PixelRect;

/// BGRA pixels to write into `target` of a texture, read from `bytes`
/// starting at `offset` with rows `bytes_per_row` apart.
pub(crate) struct BgraRect<'a> {
    pub(crate) bytes: &'a [u8],
    pub(crate) offset: u64,
    pub(crate) bytes_per_row: u32,
    pub(crate) target: PixelRect,
}

/// A tightly packed BGRA image read back from the GPU.
pub(crate) struct BgraImage {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) bytes: Vec<u8>,
}
