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

        let viewport_size_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("viewport_size"),
            contents: bytemuck::cast_slice(&[
                viewport_width as f32,
                viewport_height as f32,
                1.0f32,
                0.0f32,
            ]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let triangle_bind_group_layout =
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
            });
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

        let triangle_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("triangle_shader"),
            source: wgpu::ShaderSource::Wgsl(VIEWPORT_SHADER_SRC.into()),
        });
        let triangle_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("triangle_pipeline_layout"),
                bind_group_layouts: &[Some(&triangle_bind_group_layout)],
                immediate_size: 0,
            });
        let vertex_size = std::mem::size_of::<GpuVertex>() as u64;
        let triangle_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("triangle_pipeline"),
            layout: Some(&triangle_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &triangle_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: vertex_size,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x2,
                            offset: 0,
                            shader_location: 0,
                        },
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32,
                            offset: 8,
                            shader_location: 1,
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
                    ],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &triangle_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Bgra8Unorm,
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
        });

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

    pub fn set_palette_brightness(&mut self, brightness: f32) {
        if (brightness - self.palette_brightness).abs() < f32::EPSILON {
            return;
        }
        self.palette_brightness = brightness;
        self.queue.write_buffer(
            &self.viewport_size_buffer,
            0,
            bytemuck::cast_slice(&[
                self.viewport_width as f32,
                self.viewport_height as f32,
                brightness,
                0.0f32,
            ]),
        );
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
        self.set_palette_brightness(palette_brightness);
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
