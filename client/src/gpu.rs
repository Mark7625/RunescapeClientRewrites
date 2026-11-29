use std::sync::Arc;

use wgpu::util::DeviceExt;
use winit::window::Window;

use crate::config::GpuSettings;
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
    triangle_bind_group_layout: wgpu::BindGroupLayout,
    texture_array: wgpu::Texture,
    texture_array_view: wgpu::TextureView,
    texture_array_size: u32,
    texture_mip_levels: u32,
    triangle_vertex_buffer: wgpu::Buffer,
    triangle_vertex_capacity: usize,

    // Resolve target for the viewport pass whenever anti-aliasing is on; None means the pass
    // renders straight into viewport_target_view at one sample per pixel.
    msaa_view: Option<wgpu::TextureView>,
    sample_count: u32,
    supported_sample_counts: Vec<u32>,
    settings: GpuSettings,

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
    mip_scratch: (Vec<u8>, Vec<u8>),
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

// The client's pixels are 0xAARRGGBB, which is a Bgra8Unorm texel read back out little-endian -
// so the desktop uploads them as they are. WebGL2 has no BGRA format at all, so the web build
// uses Rgba8Unorm and puts the channels in that order on the way out (see frame_pixel).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) const FRAME_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;
#[cfg(target_arch = "wasm32")]
pub(crate) const FRAME_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

pub(crate) const VIEWPORT_TARGET_FORMAT: wgpu::TextureFormat = FRAME_FORMAT;

// One of the client's pixels, in whatever channel order this build's frame format wants, with
// `alpha` already in place.
#[inline]
fn frame_pixel(pixel: i32, alpha: u32) -> u32 {
    let pixel = pixel as u32;
    #[cfg(not(target_arch = "wasm32"))]
    {
        (pixel & 0x00ff_ffff) | alpha
    }
    #[cfg(target_arch = "wasm32")]
    {
        ((pixel & 0xff) << 16) | (pixel & 0xff00) | ((pixel >> 16) & 0xff) | alpha
    }
}

// Mirrors the Viewport struct in viewport.wgsl; the shader reads the matrix, the palette
// brightness and the extended-renderer settings out of this one buffer.
pub(crate) const VIEWPORT_UNIFORM_FLOATS: usize = 32;
pub(crate) const VIEWPORT_UNIFORM_SIZE: u64 = (VIEWPORT_UNIFORM_FLOATS * 4) as u64;

pub(crate) fn viewport_uniform(
    view: CameraView,
    width: f32,
    height: f32,
    brightness: f32,
    settings: &GpuSettings,
) -> [f32; VIEWPORT_UNIFORM_FLOATS] {
    let mut uniform = [0.0f32; VIEWPORT_UNIFORM_FLOATS];
    uniform[..16].copy_from_slice(&world_projection(
        view,
        width,
        height,
        crate::config::active_far_clip() as f32,
    ));
    uniform[16] = brightness;
    uniform[17] = if settings.fog { 1.0 } else { 0.0 };
    uniform[18] = settings.fog_depth as f32;
    uniform[19] = crate::config::active_draw_distance() as f32;
    let colour = settings.fog_colour;
    uniform[20] = ((colour >> 16) & 0xff) as f32 / 255.0;
    uniform[21] = ((colour >> 8) & 0xff) as f32 / 255.0;
    uniform[22] = (colour & 0xff) as f32 / 255.0;
    uniform[23] = 1.0;
    uniform[24] = view.origin[0];
    uniform[25] = view.origin[2];
    // The outermost ring of tiles is never drawn, so the fade has to stop one tile in.
    uniform[26] = 128.0;
    uniform[27] = (crate::config::active_scene_size() - 1) as f32 * 128.0;
    uniform[28] = if settings.bright_textures { 1.0 } else { 0.0 };
    uniform
}

fn texture_sampler(
    device: &wgpu::Device,
    settings: &GpuSettings,
) -> wgpu::Sampler {
    // Level 0 is off outright, level 1 is mipmaps with no anisotropy (which is what the gpu
    // plugin's level 1 means too), and anything above that is the anisotropy clamp.
    let mipmapped = settings.anisotropic_filtering >= 1;
    let anisotropy = settings.anisotropic_filtering.clamp(1, 16) as u16;
    // wgpu rejects an anisotropy clamp above 1 unless every filter is linear.
    let linear = settings.smooth_textures || anisotropy > 1;
    let filter = if linear {
        wgpu::FilterMode::Linear
    } else {
        wgpu::FilterMode::Nearest
    };
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("texture_sampler"),
        mag_filter: filter,
        min_filter: filter,
        mipmap_filter: if mipmapped {
            wgpu::MipmapFilterMode::Linear
        } else {
            wgpu::MipmapFilterMode::Nearest
        },
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        address_mode_w: wgpu::AddressMode::Repeat,
        lod_max_clamp: if mipmapped { 32.0 } else { 0.0 },
        anisotropy_clamp: anisotropy,
        ..Default::default()
    })
}

fn texture_mip_levels(size: u32) -> u32 {
    32 - size.max(1).leading_zeros()
}

// Falls back to the highest sample count the adapter does support rather than refusing a mode
// outright, so asking for x16 on hardware that caps at x4 still gets anti-aliased.
fn resolve_sample_count(supported: &[u32], requested: u32) -> u32 {
    if requested <= 1 {
        return 1;
    }
    supported
        .iter()
        .copied()
        .filter(|&count| count <= requested)
        .max()
        .unwrap_or(1)
}

// Box-filters one mip level down. The average is weighted by the transparency key so the
// blacked-out texels don't drag halos into the smaller levels.
fn downsample(src: &[u8], src_size: usize, dst: &mut Vec<u8>) -> usize {
    let dst_size = (src_size / 2).max(1);
    dst.clear();
    dst.resize(dst_size * dst_size * 4, 0);
    for y in 0..dst_size {
        for x in 0..dst_size {
            let mut rgb = [0u32; 3];
            let mut alpha = 0u32;
            let mut opaque = 0u32;
            for (dy, dx) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                let sx = (x * 2 + dx).min(src_size - 1);
                let sy = (y * 2 + dy).min(src_size - 1);
                let texel = (sy * src_size + sx) * 4;
                alpha += src[texel + 3] as u32;
                if src[texel + 3] == 0 {
                    continue;
                }
                opaque += 1;
                for channel in 0..3 {
                    rgb[channel] += src[texel + channel] as u32;
                }
            }
            let out = (y * dst_size + x) * 4;
            if opaque > 0 {
                for channel in 0..3 {
                    dst[out + channel] = (rgb[channel] / opaque) as u8;
                }
            }
            dst[out + 3] = (alpha / 4) as u8;
        }
    }
    dst_size
}

fn msaa_view(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    sample_count: u32,
) -> Option<wgpu::TextureView> {
    if sample_count <= 1 {
        return None;
    }
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("viewport_msaa"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count,
        dimension: wgpu::TextureDimension::D2,
        format: VIEWPORT_TARGET_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    Some(texture.create_view(&wgpu::TextureViewDescriptor::default()))
}
// Renders captured scene triangles offscreen so the ignored integration test can eyeball what
// the gpu path actually draws. Textures are substituted with white, so only geometry and
// ordering are meaningful.
#[cfg(test)]
pub fn debug_render_scene(
    vertices: &[crate::gfx::GpuVertex],
    width: u32,
    height: u32,
    brightness: f32,
    settings: &GpuSettings,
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
    let pipeline = viewport_pipeline(&device, &layout, 1);
    let uniform = viewport_uniform(camera_view(), width as f32, height as f32, brightness, settings);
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
                // The fragment stage reads the fog colour out of the same block.
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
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
    sample_count: u32,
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
        multisample: wgpu::MultisampleState {
            count: sample_count,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })
}

impl GpuPresenter {
    // Async because the browser's answer to "give me an adapter" arrives on a later turn of the
    // event loop and there is no thread to park in the meantime. The desktop caller blocks on
    // it; see main::gpu_presenter.
    #[allow(clippy::too_many_arguments)]
    pub async fn try_with_backends(
        window: Arc<Window>,
        width: u32,
        height: u32,
        viewport_x: u32,
        viewport_y: u32,
        viewport_width: u32,
        viewport_height: u32,
        texture_array_size: u32,
        backends: wgpu::Backends,
        settings: GpuSettings,
    ) -> Option<Self> {
        let settings = settings.clamped();
        let overlay_window = window.clone();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let surface = match instance.create_surface(window) {
            Ok(surface) => surface,
            Err(error) => {
                crate::platform::log(&format!("[gpu] no surface on {backends:?}: {error}"));
                return None;
            }
        };
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await;
        let adapter = match adapter {
            Ok(adapter) => adapter,
            Err(error) => {
                crate::platform::log(&format!("[gpu] no adapter on {backends:?}: {error}"));
                return None;
            }
        };
        let adapter_info = adapter.get_info();
        // Without this the sample counts a format reports are the ones WebGPU guarantees (1 and
        // 4), so MSAA x2/x8/x16 would be refused even where the adapter supports them.
        let required_features = adapter.features()
            & wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES;
        // WebGL2 cannot meet the limits WebGPU asks for as a matter of course, so the web build
        // asks for the downlevel set instead, raised to whatever this adapter does offer.
        let required_limits = if cfg!(target_arch = "wasm32") {
            wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits())
        } else {
            wgpu::Limits::default()
        };
        let device = adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_features,
                required_limits,
                ..Default::default()
            })
            .await;
        let (device, queue) = match device {
            Ok(pair) => pair,
            Err(error) => {
                crate::platform::log(&format!("[gpu] no device on {backends:?}: {error}"));
                return None;
            }
        };
        let format_flags = adapter
            .get_texture_format_features(VIEWPORT_TARGET_FORMAT)
            .flags;
        let supported_sample_counts: Vec<u32> = if format_flags
            .contains(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE)
        {
            format_flags.supported_sample_counts()
        } else {
            vec![1]
        };
        let sample_count = resolve_sample_count(&supported_sample_counts, settings.anti_aliasing);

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
        let texture_sampler = texture_sampler(&device, &settings);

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
            format: FRAME_FORMAT,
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
            format: FRAME_FORMAT,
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

        // The mip chain is always allocated and always filled; the sampler is what decides
        // whether anything below level 0 is ever read.
        let texture_mip_levels = texture_mip_levels(texture_array_size);
        let texture_array = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("texture_array"),
            size: wgpu::Extent3d {
                width: texture_array_size,
                height: texture_array_size,
                depth_or_array_layers: 50,
            },
            mip_level_count: texture_mip_levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let texture_array_view = texture_array.create_view(&wgpu::TextureViewDescriptor::default());

        let viewport_size_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("viewport_uniform"),
            size: VIEWPORT_UNIFORM_SIZE,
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

        let triangle_pipeline =
            viewport_pipeline(&device, &triangle_bind_group_layout, sample_count);
        let msaa_view = msaa_view(&device, viewport_width, viewport_height, sample_count);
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
            triangle_bind_group_layout,
            texture_array,
            texture_array_view,
            texture_array_size,
            texture_mip_levels,
            triangle_vertex_buffer,
            triangle_vertex_capacity,
            msaa_view,
            sample_count,
            supported_sample_counts,
            settings,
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
            mip_scratch: (Vec::new(), Vec::new()),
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
                *dst = frame_pixel(src, 0xFF00_0000);
            }
        } else {
            for y in 0..self.height {
                let start = y as usize * width;
                let dst_row = &mut self.upload_scratch[start..start + width];
                let src_row = &pixels[start..start + width];
                if y < vy || y >= vy + vh {
                    for (dst, &src) in dst_row.iter_mut().zip(src_row.iter()) {
                        *dst = frame_pixel(src, 0xFF00_0000);
                    }
                    continue;
                }
                let hole_start = vx as usize;
                let hole_end = (vx + vw) as usize;
                for (x, (dst, &src)) in dst_row.iter_mut().zip(src_row.iter()).enumerate() {
                    let hole =
                        x >= hole_start && x < hole_end && src & GPU_VIEWPORT_UNDRAWN != 0;
                    *dst = frame_pixel(src, if hole { 0 } else { 0xFF00_0000 });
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

    fn write_texture_mip(&self, layer: usize, level: u32, size: usize, data: &[u8]) {
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture_array,
                mip_level: level,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: layer as u32,
                },
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size as u32 * 4),
                rows_per_image: Some(size as u32),
            },
            wgpu::Extent3d {
                width: size as u32,
                height: size as u32,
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
        let (mut mip_src, mut mip_dst) = std::mem::take(&mut self.mip_scratch);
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
                // Black is the transparency key the original rasterizer uses; carrying it in
                // the alpha channel is what lets the shader keep testing it after filtering.
                rgba[i * 4 + 3] = if argb & 0xff_ffff == 0 { 0 } else { 0xff };
            }
            self.write_texture_mip(layer, 0, size, &rgba);

            mip_src.clear();
            mip_src.extend_from_slice(&rgba);
            let mut level_size = size;
            for level in 1..self.texture_mip_levels {
                level_size = downsample(&mip_src, level_size, &mut mip_dst);
                self.write_texture_mip(layer, level, level_size, &mip_dst);
                std::mem::swap(&mut mip_src, &mut mip_dst);
            }
        }
        self.texture_upload_scratch = rgba;
        self.mip_scratch = (mip_src, mip_dst);
    }

    // Everything but the fog, which is uniform data and so just rides along with the next
    // frame's viewport uniform.
    pub fn apply_settings(&mut self, settings: &GpuSettings) {
        let settings = settings.clamped();
        let previous = std::mem::replace(&mut self.settings, settings);
        if settings.anisotropic_filtering != previous.anisotropic_filtering
            || settings.smooth_textures != previous.smooth_textures
        {
            let sampler = texture_sampler(&self.device, &settings);
            self.triangle_bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("triangle_bind_group"),
                layout: &self.triangle_bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.viewport_size_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&self.texture_array_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&sampler),
                    },
                ],
            });
        }
        let sample_count =
            resolve_sample_count(&self.supported_sample_counts, settings.anti_aliasing);
        if sample_count != self.sample_count {
            self.sample_count = sample_count;
            self.triangle_pipeline = viewport_pipeline(
                &self.device,
                &self.triangle_bind_group_layout,
                sample_count,
            );
            self.msaa_view = msaa_view(
                &self.device,
                self.viewport_width,
                self.viewport_height,
                sample_count,
            );
        }
    }

    // The modes this adapter can actually anti-alias with, for the overlay to offer.
    pub fn anti_aliasing_modes(&self) -> Vec<u32> {
        let mut modes = vec![0u32];
        modes.extend(
            crate::config::ANTI_ALIASING_MODES
                .iter()
                .copied()
                .filter(|&mode| mode > 1 && self.supported_sample_counts.contains(&mode)),
        );
        modes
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
        let uniform = viewport_uniform(
            camera_view(),
            self.viewport_width as f32,
            self.viewport_height as f32,
            brightness,
            &self.settings,
        );
        self.queue
            .write_buffer(&self.viewport_size_buffer, 0, bytemuck::cast_slice(&uniform));
    }

    // Fog has to reach the pixels no geometry covers as well, or the fade would stop dead at the
    // edge of the drawn scene with the black void showing through behind it.
    fn viewport_clear_colour(&self) -> wgpu::Color {
        if !self.settings.fog || self.settings.fog_depth == 0 {
            return wgpu::Color::BLACK;
        }
        let colour = self.settings.fog_colour;
        wgpu::Color {
            r: ((colour >> 16) & 0xff) as f64 / 255.0,
            g: ((colour >> 8) & 0xff) as f64 / 255.0,
            b: (colour & 0xff) as f64 / 255.0,
            a: 1.0,
        }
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
            let (view, resolve_target) = match &self.msaa_view {
                Some(msaa) => (msaa, Some(&self.viewport_target_view)),
                None => (&self.viewport_target_view, None),
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("viewport_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(self.viewport_clear_colour()),
                        // The resolve is what the composite pass reads, so the multisampled
                        // attachment itself never needs storing back.
                        store: if resolve_target.is_some() {
                            wgpu::StoreOp::Discard
                        } else {
                            wgpu::StoreOp::Store
                        },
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
mod settings_test {
    use super::*;

    #[test]
    fn anti_aliasing_falls_back_to_what_the_adapter_supports() {
        let supported = [1u32, 2, 4];
        assert_eq!(resolve_sample_count(&supported, 0), 1, "off means one sample");
        assert_eq!(resolve_sample_count(&supported, 4), 4);
        assert_eq!(
            resolve_sample_count(&supported, 16),
            4,
            "an unsupported mode has to drop to the best one there is, not to off"
        );
        assert_eq!(resolve_sample_count(&[1], 16), 1);
    }

    #[test]
    fn the_whole_mip_chain_is_allocated_for_the_texture_size_in_use() {
        assert_eq!(texture_mip_levels(128), 8);
        assert_eq!(texture_mip_levels(64), 7);
    }

    #[test]
    fn downsampling_ignores_the_transparency_key() {
        // Three white texels and one keyed-out black one.
        let src: Vec<u8> = vec![
            255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 0, 0,
        ];
        let mut dst = Vec::new();
        assert_eq!(downsample(&src, 2, &mut dst), 1);
        assert_eq!(
            &dst[..3],
            &[255, 255, 255],
            "the keyed texel must not darken the level below it"
        );
        assert_eq!(dst[3], 191, "alpha still averages, so the key stays soft");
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
        render_centre_with(vertices, &GpuSettings::default())
    }

    fn render_centre_with(
        vertices: &[GpuVertex],
        settings: &GpuSettings,
    ) -> Option<(u8, u8, u8)> {
        let (device, queue) = headless()?;
        let (width, height) = (64u32, 64u32);
        let layout = viewport_bind_group_layout(&device);
        let pipeline = viewport_pipeline(&device, &layout, 1);

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: VIEWPORT_UNIFORM_SIZE,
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
        let uniform = viewport_uniform(view, width as f32, height as f32, 0.8, settings);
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
    fn fog_replaces_the_colour_of_geometry_past_the_scene_edge() {
        let hsl = 0x3a5u32;
        let fogged = GpuSettings {
            fog: true,
            fog_depth: 20,
            fog_colour: 0x3366cc,
            ..GpuSettings::default()
        };
        // The camera sits at the world origin, so the quad is outside the scene box entirely and
        // every one of its pixels is as far into the fade as the fade goes.
        let Some(with_fog) = render_centre_with(&quad(400.0, hsl), &fogged) else {
            eprintln!("no gpu adapter available, skipping");
            return;
        };
        assert_eq!(
            (with_fog.0 as i32, with_fog.1 as i32, with_fog.2 as i32),
            (0x33, 0x66, 0xcc),
            "fully fogged geometry must come out the fog colour"
        );

        let depthless = GpuSettings {
            fog_depth: 0,
            ..fogged
        };
        let without_fog =
            render_centre_with(&quad(400.0, hsl), &depthless).expect("adapter disappeared");
        let unfogged = render_centre(&quad(400.0, hsl)).expect("adapter disappeared");
        assert_eq!(
            without_fog, unfogged,
            "a zero fog depth has to behave as if fog were switched off"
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
        let pipeline = viewport_pipeline(&device, &layout, 1);

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: VIEWPORT_UNIFORM_SIZE,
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
        let uniform = viewport_uniform(
            view,
            width as f32,
            height as f32,
            brightness,
            &GpuSettings::default(),
        );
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
