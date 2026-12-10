use crate::render::PixelRect;

/// BGRA pixels to write into `target` of a texture, read from `bytes`
/// starting at `offset` with rows `bytes_per_row` apart.
pub(crate) struct BgraRect<'a> {
    pub(crate) bytes: &'a [u8],
    pub(crate) offset: u64,
    pub(crate) bytes_per_row: u32,
    pub(crate) target: PixelRect,
}

/// A tightly packed premultiplied BGRA image used for software-painted surfaces.
#[derive(Clone)]
pub(crate) struct BgraImage {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) bytes: Vec<u8>,
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
impl BgraImage {
    pub(crate) fn new(width: u32, height: u32) -> Self {
        let len = (width as usize)
            .saturating_mul(height as usize)
            .saturating_mul(4);
        Self {
            width,
            height,
            bytes: vec![0; len],
        }
    }

    /// Resizes the image when `size` changed and copies `rects` into it.
    pub(crate) fn apply_rects(
        &mut self,
        (width, height): (u32, u32),
        rects: &[BgraRect<'_>],
    ) -> bool {
        let Some(total) = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
        else {
            return false;
        };
        if self.width != width || self.height != height || self.bytes.len() != total {
            self.width = width;
            self.height = height;
            self.bytes.clear();
            self.bytes.resize(total, 0);
        }
        let dst_stride = width as usize * 4;
        for rect in rects {
            let x = rect.target.x as usize;
            let y = rect.target.y as usize;
            let w = rect.target.width as usize;
            let h = rect.target.height as usize;
            if w == 0 || h == 0 || x + w > width as usize || y + h > height as usize {
                return false;
            }
            let row_bytes = w * 4;
            let src_stride = rect.bytes_per_row as usize;
            let base = rect.offset as usize;
            if src_stride < row_bytes {
                return false;
            }
            for row in 0..h {
                let src_start = base + row * src_stride;
                let src_end = src_start + row_bytes;
                let dst_start = (y + row) * dst_stride + x * 4;
                let Some(src) = rect.bytes.get(src_start..src_end) else {
                    return false;
                };
                self.bytes[dst_start..dst_start + row_bytes].copy_from_slice(src);
            }
        }
        true
    }
}
