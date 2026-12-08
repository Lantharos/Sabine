use crate::window::style::Color;
use bytemuck::{Pod, Zeroable};

use crate::render::{LineCommand, RectCommand, RoundedRectCommand};

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct Globals {
    pub viewport: [f32; 2],
    pub _padding: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct RectVertex {
    position: [f32; 2],
    /// Where the vertex sits within its shape, which may be turned.
    local: [f32; 2],
    rect_size: [f32; 2],
    color: [f32; 4],
    radius: f32,
}

/// Erases the destination by the shape's coverage.
pub(crate) const CUTOUT_BLENDING: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
};

pub(crate) fn create_rounded_rect_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    globals_bind_group_layout: &wgpu::BindGroupLayout,
    blend: wgpu::BlendState,
) -> wgpu::RenderPipeline {
    const ATTRIBUTES: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
        0 => Float32x2,
        1 => Float32x2,
        2 => Float32x2,
        3 => Float32x4,
        4 => Float32
    ];

    let shader = device.create_shader_module(wgpu::include_wgsl!("rounded_rect.wgsl"));
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("sabine rounded rect pipeline layout"),
        bind_group_layouts: &[Some(globals_bind_group_layout)],
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("sabine rounded rect pipeline"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<RectVertex>() as wgpu::BufferAddress,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &ATTRIBUTES,
            })],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            unclipped_depth: false,
            polygon_mode: wgpu::PolygonMode::Fill,
            conservative: false,
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(blend),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

pub(crate) fn push_rect_command(vertices: &mut Vec<RectVertex>, command: &RectCommand, scale: f32) {
    push_rect(
        vertices,
        [command.x, command.y, command.width, command.height],
        0.0,
        command.color,
        scale,
    );
}

pub(crate) fn push_rounded_rect_command(
    vertices: &mut Vec<RectVertex>,
    command: &RoundedRectCommand,
    scale: f32,
) {
    push_rect(
        vertices,
        [command.x, command.y, command.width, command.height],
        command.radius,
        command.color,
        scale,
    );
}

/// A stroke with round ends, drawn as a capsule turned along it, with a
/// pixel to spare around it for its smoothed edge.
pub(crate) fn push_line_command(vertices: &mut Vec<RectVertex>, command: &LineCommand, scale: f32) {
    let from = command.from.map(|value| value * scale);
    let to = command.to.map(|value| value * scale);
    let width = command.width * scale;
    let delta = [to[0] - from[0], to[1] - from[1]];
    let length = delta[0].hypot(delta[1]);
    let along = if length > 0.0 {
        [delta[0] / length, delta[1] / length]
    } else {
        [1.0, 0.0]
    };
    let across = [-along[1], along[0]];
    let reach = width * 0.5 + 1.0;
    let [r, g, b] = command.color.linear_rgb();
    let color = [r, g, b, command.color.a];
    let corner = |forward: f32, side: f32| {
        let forward_reach = if forward < 0.0 {
            -reach
        } else {
            length + reach
        };
        let side_reach = side * reach;
        RectVertex {
            position: [
                from[0] + along[0] * forward_reach + across[0] * side_reach,
                from[1] + along[1] * forward_reach + across[1] * side_reach,
            ],
            local: [forward_reach + width * 0.5, side_reach + width * 0.5],
            rect_size: [length + width, width],
            color,
            radius: width * 0.5,
        }
    };
    let (start_left, start_right) = (corner(-1.0, -1.0), corner(-1.0, 1.0));
    let (end_left, end_right) = (corner(1.0, -1.0), corner(1.0, 1.0));
    vertices.extend([
        start_left,
        end_left,
        end_right,
        start_left,
        end_right,
        start_right,
    ]);
}

/// The color a frame is cleared to, premultiplied as blending over a
/// transparent frame leaves the colors drawn into it.
pub(crate) fn clear_color(color: Color) -> wgpu::Color {
    let [r, g, b] = color.linear_rgb().map(|channel| channel * color.a);
    wgpu::Color {
        r: f64::from(r),
        g: f64::from(g),
        b: f64::from(b),
        a: f64::from(color.a),
    }
}

fn push_rect(
    vertices: &mut Vec<RectVertex>,
    bounds: [f32; 4],
    radius: f32,
    color: Color,
    scale: f32,
) {
    let [x, y, width, height] = bounds;
    let x = x * scale;
    let y = y * scale;
    let width = width * scale;
    let height = height * scale;
    let radius = radius * scale;
    let rect_size = [width, height];
    let [r, g, b] = color.linear_rgb();
    let color = [r, g, b, color.a];
    let points = [
        [x, y],
        [x + width, y],
        [x + width, y + height],
        [x, y],
        [x + width, y + height],
        [x, y + height],
    ];

    vertices.extend(points.map(|position| RectVertex {
        position,
        local: [position[0] - x, position[1] - y],
        rect_size,
        color,
        radius,
    }));
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct ImageVertex {
    position: [f32; 2],
    uv: [f32; 2],
}

pub(crate) fn create_image_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    globals_bind_group_layout: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    const ATTRIBUTES: [wgpu::VertexAttribute; 2] =
        wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2];

    let shader = device.create_shader_module(wgpu::include_wgsl!("image.wgsl"));

    let sampler_bind_group_layout =
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sabine image bind group layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("sabine image pipeline layout"),
        bind_group_layouts: &[
            Some(globals_bind_group_layout),
            Some(&sampler_bind_group_layout),
        ],
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("sabine image pipeline"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<ImageVertex>() as wgpu::BufferAddress,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &ATTRIBUTES,
            })],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            unclipped_depth: false,
            polygon_mode: wgpu::PolygonMode::Fill,
            conservative: false,
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                // CEF supplies premultiplied BGRA pixels. Multiplying alpha a
                // second time produces dark translucent edges over glass.
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

pub(crate) fn push_image_quad(
    vertices: &mut Vec<ImageVertex>,
    bounds: [f32; 4],
    uv_origin: [f32; 2],
    uv_size: [f32; 2],
) {
    let [x, y, width, height] = bounds;

    let positions = [
        [x, y],
        [x + width, y],
        [x + width, y + height],
        [x, y],
        [x + width, y + height],
        [x, y + height],
    ];
    let [u, v] = uv_origin;
    let [u_size, v_size] = uv_size;
    let uvs = [
        [u, v],
        [u + u_size, v],
        [u + u_size, v + v_size],
        [u, v],
        [u + u_size, v + v_size],
        [u, v + v_size],
    ];

    for i in 0..6 {
        vertices.push(ImageVertex {
            position: positions[i],
            uv: uvs[i],
        });
    }
}
