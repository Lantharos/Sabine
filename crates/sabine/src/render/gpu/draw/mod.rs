mod fonts;
pub(in crate::render::gpu) mod geometry;
mod pipelines;
pub(in crate::render::gpu) mod text;
pub(in crate::render::gpu) mod vertex_buffer;

pub(crate) use fonts::load_fonts;
pub(in crate::render::gpu) use pipelines::{Pipelines, SharedPipelines};
