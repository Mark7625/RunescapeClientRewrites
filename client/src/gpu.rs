use std::sync::Arc;

use wgpu::util::DeviceExt;
use winit::window::Window;

use crate::debug_overlay::{DebugOverlay, OverlayRequests, OverlayStats};
use crate::gfx::GpuVertex;

const COMPOSITE_SHADER_SRC: &str = include_str!("shaders/composite.wgsl");
const VIEWPORT_SHADER_SRC: &str = include_str!("shaders/viewport.wgsl");

pub(crate) const GPU_VIEWPORT_UNDRAWN: i32 = 0x0100_0000;

pub struct GpuPresenter {
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: wgpu::Surface<'static>,
    surface_config: wgpu::SurfaceConfiguration,

    quad_pipeline: wgpu::RenderPipeline,
    frame_texture: wgpu::Texture,
    frame_bind_group: wgpu::BindGroup,
    viewport_target_view: wgpu::TextureView,
    viewport_bind_group: wgpu::BindGroup,

    triangle_pipeline: wgpu::RenderPipeline,
    triangle_bind_group: wgpu::BindGroup,
    texture_array: wgpu::Texture,
    texture_array_size: u32,
    triangle_vertex_buffer: wgpu::Buffer,
    triangle_vertex_capacity: usize,

    width: u32,
    height: u32,
    viewport_x: u32,
    viewport_y: u32,
    viewport_width: u32,
    viewport_height: u32,
    upload_scratch: Vec<u32>,
    viewport_size_buffer: wgpu::Buffer,
    palette_brightness: f32,
    texture_upload_scratch: Vec<u8>,
    pub backend: wgpu::Backend,
    pub backend_name: String,
    overlay: DebugOverlay,
}

fn rect_buffer(device: &wgpu::Device, x: f32, y: f32, w: f32, h: f32) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("rect"),
        contents: bytemuck::cast_slice(&[x, y, w, h]),
        usage: wgpu::BufferUsages::UNIFORM,
    })
}

fn quad_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    rect: &wgpu::Buffer,
    view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("quad_bind_group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: rect.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

#[derive(Clone, Copy, Default)]
pub(crate) struct CameraView {
    pub origin: [f32; 3],
    pub yaw_sin: f32,
    pub yaw_cos: f32,
    pub pitch_sin: f32,
    pub pitch_cos: f32,
}

thread_local! {
    static CAMERA_VIEW: std::cell::Cell<CameraView> = const {
        std::cell::Cell::new(CameraView {
            origin: [0.0; 3],
            yaw_sin: 0.0,
            yaw_cos: 1.0,
            pitch_sin: 0.0,
            pitch_cos: 1.0,
        })
    };
}

pub(crate) fn set_camera_view(view: CameraView) {
    CAMERA_VIEW.with(|c| c.set(view));
}

pub(crate) fn camera_view() -> CameraView {
    CAMERA_VIEW.with(|c| c.get())
}

pub(crate) fn camera_origin() -> [f32; 3] {
    CAMERA_VIEW.with(|c| c.get().origin)
}

pub(crate) fn world_projection(view: CameraView, width: f32, height: f32, far: f32) -> [f32; 16] {
    let (xs, xc) = (view.yaw_sin, view.yaw_cos);
    let (ys, yc) = (view.pitch_sin, view.pitch_cos);

    let r0 = [xc, 0.0, xs];
    let r1 = [xs * ys, yc, -xc * ys];
    let r2 = [-xs * yc, ys, xc * yc];

    let sx = 1024.0 / width;
    let sy = 1024.0 / height;
    let near = 50.0f32;
    let a = far / (far - near);
    let b = -far * near / (far - near);

    let dot = |r: [f32; 3]| -> f32 {
        r[0] * view.origin[0] + r[1] * view.origin[1] + r[2] * view.origin[2]
    };
    let (t0, t1, t2) = (dot(r0), dot(r1), dot(r2));

    [
        sx * r0[0],
        -sy * r1[0],
        a * r2[0],
        r2[0],
        sx * r0[1],
        -sy * r1[1],
        a * r2[1],
        r2[1],
        sx * r0[2],
        -sy * r1[2],
        a * r2[2],
        r2[2],
        -sx * t0,
        sy * t1,
        -a * t2 + b,
        -t2,
    ]
}

pub(crate) const VIEWPORT_TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;
// Renders captured scene triangles offscreen so the ignored integration test can eyeball what
// the gpu path actually draws. Textures are substituted with white, so only geometry and
// ordering are meaningful.
#[cfg(test)]
pub fn debug_render_scene(
    vertices: &[crate::gfx::GpuVertex],
    width: u32,
    height: u32,
    brightness: f32,
) -> Option<Vec<u8>> {
    use wgpu::util::DeviceExt;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::all(),
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
        apply_limit_buckets: false,
    }))
    .ok()?;
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()?;

    let layout = viewport_bind_group_layout(&device);
    let pipeline = viewport_pipeline(&device, &layout);
    let mut uniform = [0.0f32; 20];
    uniform[..16].copy_from_slice(&world_projection(
        camera_view(),
        width as f32,
        height as f32,
        crate::config::active_far_clip() as f32,
    ));
    uniform[16] = brightness;
    let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::cast_slice(&uniform),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let layers = 50u32;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: layers,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &vec![255u8; (4 * layers) as usize],
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: layers,
        },
    );
    let texture_view = texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    });
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor::default());
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&texture_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(&sampler),
            },
        ],
    });
    let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::cast_slice(vertices),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: VIEWPORT_TARGET_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let row = (width * 4).div_ceil(256) * 256;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (row * height) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.set_vertex_buffer(0, vertex_buffer.slice(..));
        pass.draw(0..vertices.len() as u32, 0..1);
    }
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &target,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    let slice = readback.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    let _ = device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: None,
    });
    let data = slice.get_mapped_range().ok()?;
    let mut out = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let src = (y * row + x * 4) as usize;
            let dst = ((y * width + x) * 4) as usize;
            out[dst] = data[src + 2];
            out[dst + 1] = data[src + 1];
            out[dst + 2] = data[src];
            out[dst + 3] = 255;
        }
    }
    Some(out)
}

pub(crate) const VERTEX_ATTRIBUTES: &[wgpu::VertexAttribute] = &[
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x3,
        offset: 0,
        shader_location: 0,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Uint32,
        offset: 12,
        shader_location: 2,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x2,
        offset: 16,
        shader_location: 3,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Sint32,
        offset: 24,
        shader_location: 4,
    },
];

pub(crate) fn viewport_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("triangle_bind_group_layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2Array,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

pub(crate) fn viewport_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("triangle_shader"),
        source: wgpu::ShaderSource::Wgsl(VIEWPORT_SHADER_SRC.into()),
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("triangle_pipeline_layout"),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("triangle_pipeline"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<GpuVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: VERTEX_ATTRIBUTES,
            })],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: VIEWPORT_TARGET_FORMAT,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

impl GpuPresenter {
    #[allow(clippy::too_many_arguments)]
    pub fn try_with_backends(
        window: Arc<Window>,
        width: u32,
        height: u32,
        viewport_x: u32,
        viewport_y: u32,
        viewport_width: u32,
        viewport_height: u32,
        texture_array_size: u32,
        backends: wgpu::Backends,
    ) -> Option<Self> {
        let overlay_window = window.clone();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let surface = instance.create_surface(window).ok()?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .ok()?;
        let adapter_info = adapter.get_info();
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()?;

        let caps = surface.get_capabilities(&adapter);
        let surface_format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .unwrap_or(caps.formats[0]);
        let surface_config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: surface_format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width,
            height,
            present_mode: wgpu::PresentMode::AutoNoVsync,
            desired_maximum_frame_latency: 2,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
        };
        surface.configure(&device, &surface_config);

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let texture_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            ..Default::default()
        });

        let quad_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("quad_bind_group_layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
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
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });
        let quad_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("quad_shader"),
            source: wgpu::ShaderSource::Wgsl(COMPOSITE_SHADER_SRC.into()),
        });
        let quad_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("quad_pipeline_layout"),
            bind_group_layouts: &[Some(&quad_bind_group_layout)],
            immediate_size: 0,
        });
        let quad_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("quad_pipeline"),
            layout: Some(&quad_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &quad_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &quad_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let frame_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("frame"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Bgra8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let frame_view = frame_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let frame_rect = rect_buffer(&device, 0.0, 0.0, 1.0, 1.0);
        let frame_bind_group = quad_bind_group(
            &device,
            &quad_bind_group_layout,
            &frame_rect,
            &frame_view,
            &sampler,
        );

        let viewport_target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("viewport_target"),
            size: wgpu::Extent3d {
                width: viewport_width,
                height: viewport_height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Bgra8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let viewport_target_view =
            viewport_target.create_view(&wgpu::TextureViewDescriptor::default());
        let viewport_rect = rect_buffer(&device, 0.0, 0.0, 1.0, 1.0);
        let viewport_bind_group = quad_bind_group(
            &device,
            &quad_bind_group_layout,
            &viewport_rect,
            &viewport_target_view,
            &sampler,
        );

        let texture_array = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("texture_array"),
            size: wgpu::Extent3d {
                width: texture_array_size,
                height: texture_array_size,
                depth_or_array_layers: 50,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let texture_array_view = texture_array.create_view(&wgpu::TextureViewDescriptor::default());

        let viewport_size_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("viewport_uniform"),
            size: 80,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let triangle_bind_group_layout = viewport_bind_group_layout(&device);
        let triangle_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("triangle_bind_group"),
            layout: &triangle_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: viewport_size_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&texture_array_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&texture_sampler),
                },
            ],
        });

        let triangle_pipeline = viewport_pipeline(&device, &triangle_bind_group_layout);
        let vertex_size = std::mem::size_of::<GpuVertex>() as u64;

        let triangle_vertex_capacity = 1 << 16;
        let triangle_vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("triangle_vertices"),
            size: vertex_size * triangle_vertex_capacity as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let overlay = DebugOverlay::new(&overlay_window, &device, surface_format);

        Some(GpuPresenter {
            device,
            queue,
            surface,
            surface_config,
            quad_pipeline,
            frame_texture,
            frame_bind_group,
            viewport_target_view,
            viewport_bind_group,
            triangle_pipeline,
            triangle_bind_group,
            texture_array,
            texture_array_size,
            triangle_vertex_buffer,
            triangle_vertex_capacity,
            width,
            height,
            viewport_x,
            viewport_y,
            viewport_width,
            viewport_height,
            upload_scratch: vec![0u32; (width * height) as usize],
            viewport_size_buffer,
            palette_brightness: 1.0,
            texture_upload_scratch: Vec::new(),
            backend: adapter_info.backend,
            backend_name: format!("{:?}", adapter_info.backend),
            overlay,
        })
    }

    fn upload_frame_texture(&mut self, pixels: &[i32], key_viewport_hole: bool) {
        let (vx, vy, vw, vh) = (
            self.viewport_x,
            self.viewport_y,
            self.viewport_width,
            self.viewport_height,
        );
        let width = self.width as usize;
        if !key_viewport_hole {
            for (dst, &src) in self.upload_scratch.iter_mut().zip(pixels.iter()) {
                *dst = (src as u32 & 0x00FF_FFFF) | 0xFF00_0000;
            }
        } else {
            for y in 0..self.height {
                let start = y as usize * width;
                let dst_row = &mut self.upload_scratch[start..start + width];
                let src_row = &pixels[start..start + width];
                if y < vy || y >= vy + vh {
                    for (dst, &src) in dst_row.iter_mut().zip(src_row.iter()) {
                        *dst = (src as u32 & 0x00FF_FFFF) | 0xFF00_0000;
                    }
                    continue;
                }
                let hole_start = vx as usize;
                let hole_end = (vx + vw) as usize;
                for (x, (dst, &src)) in dst_row.iter_mut().zip(src_row.iter()).enumerate() {
                    let hole =
                        x >= hole_start && x < hole_end && src & GPU_VIEWPORT_UNDRAWN != 0;
                    *dst = (src as u32 & 0x00FF_FFFF) | if hole { 0 } else { 0xFF00_0000 };
                }
            }
        }
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.frame_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&self.upload_scratch),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(self.width * 4),
                rows_per_image: Some(self.height),
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
    }

    fn upload_textures(&mut self, textures: &[(usize, Vec<i32>, usize)]) {
        if textures.is_empty() {
            return;
        }
        let size = self.texture_array_size as usize;
        let mut rgba = std::mem::take(&mut self.texture_upload_scratch);
        rgba.clear();
        rgba.resize(size * size * 4, 0);
        for (layer, texels, texel_size) in textures.iter() {
            let layer = *layer;
            if *texel_size != size {
                continue;
            }
            for (i, &argb) in texels.iter().enumerate().take(size * size) {
                rgba[i * 4] = ((argb >> 16) & 0xff) as u8;
                rgba[i * 4 + 1] = ((argb >> 8) & 0xff) as u8;
                rgba[i * 4 + 2] = (argb & 0xff) as u8;
                rgba[i * 4 + 3] = 0xff;
            }
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.texture_array,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: 0,
                        z: layer as u32,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.texture_array_size * 4),
                    rows_per_image: Some(self.texture_array_size),
                },
                wgpu::Extent3d {
                    width: self.texture_array_size,
                    height: self.texture_array_size,
                    depth_or_array_layers: 1,
                },
            );
        }
        self.texture_upload_scratch = rgba;
    }

    fn upload_triangles(&mut self, triangles: &[GpuVertex]) {
        if triangles.len() > self.triangle_vertex_capacity {
            let vertex_size = std::mem::size_of::<GpuVertex>() as u64;
            self.triangle_vertex_capacity = triangles.len().next_power_of_two();
            self.triangle_vertex_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("triangle_vertices"),
                size: vertex_size * self.triangle_vertex_capacity as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if !triangles.is_empty() {
            self.queue
                .write_buffer(&self.triangle_vertex_buffer, 0, bytemuck::cast_slice(triangles));
        }
    }

    pub fn set_overlay_visible(&mut self, visible: bool) {
        self.overlay.set_visible(visible);
    }

    fn update_viewport_uniform(&mut self, brightness: f32) {
        self.palette_brightness = brightness;
        let projection = world_projection(
            camera_view(),
            self.viewport_width as f32,
            self.viewport_height as f32,
            crate::config::active_far_clip() as f32,
        );
        let mut uniform = [0.0f32; 20];
        uniform[..16].copy_from_slice(&projection);
        uniform[16] = brightness;
        self.queue
            .write_buffer(&self.viewport_size_buffer, 0, bytemuck::cast_slice(&uniform));
    }

    pub fn set_vsync(&mut self, vsync: bool) {
        let present_mode = if vsync {
            wgpu::PresentMode::AutoVsync
        } else {
            wgpu::PresentMode::AutoNoVsync
        };
        if self.surface_config.present_mode == present_mode {
            return;
        }
        self.surface_config.present_mode = present_mode;
        self.surface.configure(&self.device, &self.surface_config);
    }

    pub fn overlay_visible(&self) -> bool {
        self.overlay.visible()
    }

    // Called before this presenter is dropped so the device isn't torn down with work still in
    // flight. The timeout matters more than the wait itself: a wedged GPU must not be able to
    // block the event loop indefinitely just because the user picked a different backend.
    pub fn wait_for_gpu_idle(&self) {
        let _ = self.device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(std::time::Duration::from_secs(1)),
        });
    }

    pub fn handle_overlay_event(&mut self, window: &Window, event: &winit::event::WindowEvent) -> bool {
        self.overlay.handle_window_event(window, event)
    }

    pub fn take_overlay_requests(&mut self) -> OverlayRequests {
        self.overlay.take_requests()
    }

    pub fn present(&mut self, window: &Window, pixels: &[i32], stats: &OverlayStats) {
        self.upload_frame_texture(pixels, false);
        let surface_texture = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture)
            | wgpu::CurrentSurfaceTexture::Suboptimal(texture) => texture,
            _ => return,
        };
        let view = surface_texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("present_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.quad_pipeline);
            pass.set_bind_group(0, &self.frame_bind_group, &[]);
            pass.draw(0..6, 0..1);
        }
        self.overlay.render(
            window,
            &self.device,
            &self.queue,
            &mut encoder,
            &view,
            self.width,
            self.height,
            stats,
            &self.backend_name,
        );
        self.queue.submit(Some(encoder.finish()));
        self.queue.present(surface_texture);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn present_with_viewport(
        &mut self,
        window: &Window,
        pixels: &[i32],
        triangles: &[GpuVertex],
        textures: &[(usize, Vec<i32>, usize)],
        palette_brightness: f32,
        stats: &OverlayStats,
    ) {
        self.update_viewport_uniform(palette_brightness);
        self.upload_textures(textures);
        self.upload_triangles(triangles);
        self.upload_frame_texture(pixels, true);

        let surface_texture = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture)
            | wgpu::CurrentSurfaceTexture::Suboptimal(texture) => texture,
            _ => return,
        };
        let surface_view = surface_texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("viewport_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.viewport_target_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if !triangles.is_empty() {
                pass.set_pipeline(&self.triangle_pipeline);
                pass.set_bind_group(0, &self.triangle_bind_group, &[]);
                pass.set_vertex_buffer(0, self.triangle_vertex_buffer.slice(..));
                pass.draw(0..triangles.len() as u32, 0..1);
            }
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("composite_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &surface_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.quad_pipeline);
            pass.set_viewport(
                self.viewport_x as f32,
                self.viewport_y as f32,
                self.viewport_width as f32,
                self.viewport_height as f32,
                0.0,
                1.0,
            );
            pass.set_bind_group(0, &self.viewport_bind_group, &[]);
            pass.draw(0..6, 0..1);
            pass.set_viewport(0.0, 0.0, self.width as f32, self.height as f32, 0.0, 1.0);
            pass.set_bind_group(0, &self.frame_bind_group, &[]);
            pass.draw(0..6, 0..1);
        }
        self.overlay.render(
            window,
            &self.device,
            &self.queue,
            &mut encoder,
            &surface_view,
            self.width,
            self.height,
            stats,
            &self.backend_name,
        );
        self.queue.submit(Some(encoder.finish()));
        self.queue.present(surface_texture);
    }
}

#[cfg(test)]
mod projection_test {
    use super::*;

    fn cpu_ndc(
        world: [i32; 3],
        camera: [i32; 3],
        yaw: (i32, i32),
        pitch: (i32, i32),
        width: i32,
        height: i32,
    ) -> Option<[f32; 2]> {
        let dx = world[0] - camera[0];
        let dh = world[1] - camera[1];
        let dy = world[2] - camera[2];
        let vx = (dy * yaw.0 + dx * yaw.1) >> 16;
        let t = (dy * yaw.1 - dx * yaw.0) >> 16;
        let vy = (dh * pitch.1 - t * pitch.0) >> 16;
        let vz = (dh * pitch.0 + t * pitch.1) >> 16;
        if vz < 50 {
            return None;
        }
        let screen_x = width / 2 + ((vx << 9) / vz);
        let screen_y = height / 2 + ((vy << 9) / vz);
        Some([
            (screen_x as f32 / width as f32) * 2.0 - 1.0,
            1.0 - (screen_y as f32 / height as f32) * 2.0,
        ])
    }

    fn gpu_ndc(matrix: [f32; 16], world: [i32; 3]) -> [f32; 3] {
        let v = [world[0] as f32, world[1] as f32, world[2] as f32, 1.0];
        let mut clip = [0.0f32; 4];
        for row in 0..4 {
            for col in 0..4 {
                clip[row] += matrix[col * 4 + row] * v[col];
            }
        }
        [clip[0] / clip[3], clip[1] / clip[3], clip[2] / clip[3]]
    }

    #[test]
    fn shader_projection_matches_the_cpu_projection() {
        let (width, height) = (512, 334);
        let sine: Vec<i32> = (0..2048)
            .map(|i| ((i as f64 * std::f64::consts::TAU / 2048.0).sin() * 65536.0) as i32)
            .collect();
        let cosine: Vec<i32> = (0..2048)
            .map(|i| ((i as f64 * std::f64::consts::TAU / 2048.0).cos() * 65536.0) as i32)
            .collect();

        let camera = [6400, -980, 6400];
        let mut checked = 0;
        let mut worst = 0.0f32;

        for &yaw_angle in &[0usize, 137, 512, 900, 1500, 2000] {
            for &pitch_angle in &[128usize, 200, 300, 383] {
                let yaw = (sine[yaw_angle], cosine[yaw_angle]);
                let pitch = (sine[pitch_angle], cosine[pitch_angle]);
                let view = CameraView {
                    origin: [camera[0] as f32, camera[1] as f32, camera[2] as f32],
                    yaw_sin: yaw.0 as f32 / 65536.0,
                    yaw_cos: yaw.1 as f32 / 65536.0,
                    pitch_sin: pitch.0 as f32 / 65536.0,
                    pitch_cos: pitch.1 as f32 / 65536.0,
                };
                let matrix =
                    world_projection(view, width as f32, height as f32, 3500.0);

                for dx in [-3000, -1800, -900, -300, 0, 400, 1100, 2200, 3000] {
                    for dz in [-3000, -1800, -900, -300, 0, 400, 1100, 2200, 3000] {
                        for dh in [-600, -200, 0, 200, 500] {
                            let world = [camera[0] + dx, camera[1] + dh, camera[2] + dz];
                            let Some(expected) =
                                cpu_ndc(world, camera, yaw, pitch, width, height)
                            else {
                                continue;
                            };
                            let actual = gpu_ndc(matrix, world);
                            if expected[0].abs() > 1.5 || expected[1].abs() > 1.5 {
                                continue;
                            }
                            worst = worst
                                .max((expected[0] - actual[0]).abs())
                                .max((expected[1] - actual[1]).abs());
                            checked += 1;
                        }
                    }
                }
            }
        }

        assert!(checked > 100, "expected a meaningful sample, got {checked}");
        assert!(
            worst < 0.02,
            "gpu projection diverges from the cpu projection by {worst} ndc over {checked} points, beyond the integer truncation in the cpu reference"
        );
    }
}

#[cfg(test)]
mod offscreen_test {
    use super::*;

    static HEADLESS: std::sync::OnceLock<Option<(wgpu::Device, wgpu::Queue)>> =
        std::sync::OnceLock::new();

    fn headless() -> Option<&'static (wgpu::Device, wgpu::Queue)> {
        HEADLESS
            .get_or_init(|| {
                let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
                    backends: wgpu::Backends::all(),
                    ..wgpu::InstanceDescriptor::new_without_display_handle()
                });
                let adapter =
                    pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                        power_preference: wgpu::PowerPreference::HighPerformance,
                        compatible_surface: None,
                        force_fallback_adapter: false,
                        apply_limit_buckets: false,
                    }))
                    .ok()?;
                pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()
            })
            .as_ref()
    }


    fn render_centre(vertices: &[GpuVertex]) -> Option<(u8, u8, u8)> {
        let (device, queue) = headless()?;
        let (width, height) = (64u32, 64u32);
        let layout = viewport_bind_group_layout(&device);
        let pipeline = viewport_pipeline(&device, &layout);

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 80,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let view = CameraView {
            origin: [0.0, 0.0, 0.0],
            yaw_sin: 0.0,
            yaw_cos: 1.0,
            pitch_sin: 0.0,
            pitch_cos: 1.0,
        };
        let mut uniform = [0.0f32; 20];
        uniform[..16].copy_from_slice(&world_projection(
            view,
            width as f32,
            height as f32,
            3500.0,
        ));
        uniform[16] = 0.8;
        queue.write_buffer(&uniform_buffer, 0, bytemuck::cast_slice(&uniform));

        let texture_array = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let texture_view = texture_array.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&texture_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: VIEWPORT_TARGET_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (width * height * 4) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder =
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.set_vertex_buffer(0, vertex_buffer.slice(..));
            pass.draw(0..vertices.len() as u32, 0..1);
        }
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(Some(encoder.finish()));

        let slice = readback.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        let _ = device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(std::time::Duration::from_secs(10)),
        });
        let data = slice.get_mapped_range().expect("failed to map readback buffer");
        let centre = (((height / 2) * width + width / 2) * 4) as usize;
        let pixel = (data[centre + 2], data[centre + 1], data[centre]);
        drop(data);
        Some(pixel)
    }

    fn quad(depth: f32, hsl: u32) -> [GpuVertex; 3] {
        let span = 4000.0f32;
        [
            GpuVertex {
                world: [-span, -span, depth],
                hsl,
                uv: [0.0; 2],
                texture_id: -1,
            },
            GpuVertex {
                world: [span, -span, depth],
                hsl,
                uv: [0.0; 2],
                texture_id: -1,
            },
            GpuVertex {
                world: [0.0, span, depth],
                hsl,
                uv: [0.0; 2],
                texture_id: -1,
            },
        ]
    }

    #[test]
    fn the_last_submitted_surface_is_the_one_that_shows() {
        let near_hsl = 0x3a5u32;
        let far_hsl = 0x05fu32;

        let mut near_last = Vec::new();
        near_last.extend_from_slice(&quad(1200.0, far_hsl));
        near_last.extend_from_slice(&quad(300.0, near_hsl));

        let mut far_last = Vec::new();
        far_last.extend_from_slice(&quad(300.0, near_hsl));
        far_last.extend_from_slice(&quad(1200.0, far_hsl));

        let Some(near_wins) = render_centre(&near_last) else {
            eprintln!("no gpu adapter available, skipping");
            return;
        };
        let far_wins = render_centre(&far_last).expect("adapter disappeared");

        let mut rasterizer = crate::rasterizer::Rasterizer::new(false);
        rasterizer.calculate_palette(0.8);
        let rgb = |hsl: u32| {
            let packed = rasterizer.hsl_to_rgb[hsl as usize];
            (
                ((packed >> 16) & 0xff) as i32,
                ((packed >> 8) & 0xff) as i32,
                (packed & 0xff) as i32,
            )
        };
        let close = |got: (u8, u8, u8), want: (i32, i32, i32)| {
            (got.0 as i32 - want.0).abs() <= 2
                && (got.1 as i32 - want.1).abs() <= 2
                && (got.2 as i32 - want.2).abs() <= 2
        };

        assert!(
            close(near_wins, rgb(near_hsl)),
            "submitting the near surface last did not put it on top: got {near_wins:?}"
        );
        assert!(
            close(far_wins, rgb(far_hsl)),
            "a depth test overrode the painter ordering the scene walk produces: got {far_wins:?}"
        );
    }

    #[test]
    fn viewport_pipeline_draws_the_expected_palette_colour() {
        let Some((device, queue)) = headless() else {
            eprintln!("no gpu adapter available, skipping");
            return;
        };

        let (width, height) = (64u32, 64u32);
        let layout = viewport_bind_group_layout(&device);
        let pipeline = viewport_pipeline(&device, &layout);

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 80,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let view = CameraView {
            origin: [0.0, 0.0, 0.0],
            yaw_sin: 0.0,
            yaw_cos: 1.0,
            pitch_sin: 0.0,
            pitch_cos: 1.0,
        };
        let brightness = 0.8f32;
        let mut uniform = [0.0f32; 20];
        uniform[..16].copy_from_slice(&world_projection(
            view,
            width as f32,
            height as f32,
            3500.0,
        ));
        uniform[16] = brightness;
        queue.write_buffer(&uniform_buffer, 0, bytemuck::cast_slice(&uniform));

        let texture_array = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let texture_view = texture_array.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&texture_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        let hsl = 0x3a5u32;
        let depth = 400.0f32;
        let span = 4000.0f32;
        let vertices = [
            GpuVertex {
                world: [-span, -span, depth],
                hsl,
                uv: [0.0; 2],
                texture_id: -1,
            },
            GpuVertex {
                world: [span, -span, depth],
                hsl,
                uv: [0.0; 2],
                texture_id: -1,
            },
            GpuVertex {
                world: [0.0, span, depth],
                hsl,
                uv: [0.0; 2],
                texture_id: -1,
            },
        ];
        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });

        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: VIEWPORT_TARGET_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (width * height * 4) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder =
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.set_vertex_buffer(0, vertex_buffer.slice(..));
            pass.draw(0..3, 0..1);
        }
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(Some(encoder.finish()));

        let slice = readback.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        let _ = device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(std::time::Duration::from_secs(10)),
        });
        let data = slice.get_mapped_range().expect("failed to map readback buffer");
        let centre = (((height / 2) * width + width / 2) * 4) as usize;
        let (b, g, r) = (data[centre], data[centre + 1], data[centre + 2]);
        drop(data);

        let mut rasterizer = crate::rasterizer::Rasterizer::new(false);
        rasterizer.calculate_palette(brightness as f64);
        let expected = rasterizer.hsl_to_rgb[hsl as usize];
        let (er, eg, eb) = (
            ((expected >> 16) & 0xff) as i32,
            ((expected >> 8) & 0xff) as i32,
            (expected & 0xff) as i32,
        );
        assert!(
            (r as i32 - er).abs() <= 3 && (g as i32 - eg).abs() <= 3 && (b as i32 - eb).abs() <= 3,
            "centre pixel rgb ({r},{g},{b}) does not match the palette colour ({er},{eg},{eb})"
        );
    }
}
