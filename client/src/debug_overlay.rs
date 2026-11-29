use winit::event::WindowEvent;
use winit::window::Window;

use crate::config::{GpuSettings, MAX_ANISOTROPIC_FILTERING, MAX_FOG_DEPTH};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BackendChoice {
    Primary,
    Secondary,
    Software,
}

// What this build can present through, and what to call each. The browser has two, both of
// them the GPU, and no software blitter to fall back on.
#[cfg(not(target_arch = "wasm32"))]
pub const BACKEND_CHOICES: &[(BackendChoice, &str)] = &[
    (BackendChoice::Primary, "Primary (Vulkan/Metal/DX12)"),
    (BackendChoice::Secondary, "Secondary (GL/DX11)"),
    (BackendChoice::Software, "Software (CPU)"),
];
#[cfg(target_arch = "wasm32")]
pub const BACKEND_CHOICES: &[(BackendChoice, &str)] = &[
    (BackendChoice::Primary, "WebGPU"),
    (BackendChoice::Secondary, "WebGL"),
];

pub struct OverlayStats {
    pub backends: &'static [(BackendChoice, &'static str)],
    pub fps: i32,
    pub memory_kb: u64,
    pub fps_limit: u32,
    pub vsync: bool,
    pub draw_distance: i32,
    pub draw_distance_max: i32,
    pub gpu: GpuSettings,
    // Only the MSAA modes the adapter in use reports support for.
    pub anti_aliasing_modes: Vec<u32>,
}

#[derive(Default)]
pub struct OverlayRequests {
    pub backend: Option<BackendChoice>,
    pub vsync: Option<bool>,
    pub fps_limit: Option<u32>,
    pub draw_distance: Option<i32>,
    pub gpu: Option<GpuSettings>,
}

fn anti_aliasing_label(mode: u32) -> String {
    if mode == 0 {
        "Off".to_string()
    } else {
        format!("MSAA x{mode}")
    }
}

fn anisotropic_label(level: u32) -> String {
    match level {
        0 => "Off".to_string(),
        1 => "Mipmaps".to_string(),
        level => format!("{level}x"),
    }
}

// Rust-only: everything in here drives settings the original client has no concept of, so the
// panel is the only place they can be changed while the client is running.
fn extended_settings_ui(ui: &mut egui::Ui, stats: &OverlayStats, gpu: &mut GpuSettings) {
    egui::CollapsingHeader::new("Fog").show(ui, |ui| {
        ui.checkbox(&mut gpu.fog, "Enabled");
        ui.add(
            egui::Slider::new(&mut gpu.fog_depth, 0..=MAX_FOG_DEPTH).text("depth (tiles)"),
        );
        let mut colour = [
            ((gpu.fog_colour >> 16) & 0xff) as u8,
            ((gpu.fog_colour >> 8) & 0xff) as u8,
            (gpu.fog_colour & 0xff) as u8,
        ];
        ui.horizontal(|ui| {
            ui.label("colour");
            if egui::widgets::color_picker::color_edit_button_srgb(ui, &mut colour).changed() {
                gpu.fog_colour = ((colour[0] as u32) << 16)
                    | ((colour[1] as u32) << 8)
                    | colour[2] as u32;
            }
        });
    });

    egui::CollapsingHeader::new("Anti-aliasing").show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            for &mode in stats.anti_aliasing_modes.iter() {
                if ui
                    .selectable_label(gpu.anti_aliasing == mode, anti_aliasing_label(mode))
                    .clicked()
                {
                    gpu.anti_aliasing = mode;
                }
            }
        });
    });

    egui::CollapsingHeader::new("Textures").show(ui, |ui| {
        ui.checkbox(&mut gpu.bright_textures, "Bright textures");
        ui.checkbox(&mut gpu.smooth_textures, "Smooth (bilinear) textures");
        ui.label("Anisotropic filtering:");
        ui.horizontal_wrapped(|ui| {
            for level in [0u32, 1, 2, 4, 8, MAX_ANISOTROPIC_FILTERING] {
                if ui
                    .selectable_label(gpu.anisotropic_filtering == level, anisotropic_label(level))
                    .clicked()
                {
                    gpu.anisotropic_filtering = level;
                }
            }
        });
    });

    egui::CollapsingHeader::new("Ground blending").show(ui, |ui| {
        ui.checkbox(&mut gpu.ground_blend_underlays, "Underlays");
        ui.checkbox(&mut gpu.ground_blend_overlays, "Overlays");
        ui.label("Rebuilds the scene when changed; GPU backends only.");
    });
}

pub struct DebugOverlay {
    ctx: egui::Context,
    state: egui_winit::State,
    renderer: egui_wgpu::Renderer,
    visible: bool,
    requests: OverlayRequests,
}

impl DebugOverlay {
    pub fn new(window: &Window, device: &wgpu::Device, output_format: wgpu::TextureFormat) -> Self {
        let ctx = egui::Context::default();
        let state = egui_winit::State::new(
            ctx.clone(),
            egui::ViewportId::ROOT,
            window,
            Some(window.scale_factor() as f32),
            None,
            None,
        );
        let renderer = egui_wgpu::Renderer::new(device, output_format, Default::default());
        DebugOverlay {
            ctx,
            state,
            renderer,
            visible: false,
            requests: OverlayRequests::default(),
        }
    }

    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }

    pub fn visible(&self) -> bool {
        self.visible
    }

    pub fn take_requests(&mut self) -> OverlayRequests {
        std::mem::take(&mut self.requests)
    }

    pub fn handle_window_event(&mut self, window: &Window, event: &WindowEvent) -> bool {
        if !self.visible {
            return false;
        }
        self.state.on_window_event(window, event).consumed
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        window: &Window,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        width: u32,
        height: u32,
        stats: &OverlayStats,
        backend_name: &str,
    ) {
        if !self.visible {
            return;
        }

        let raw_input = self.state.take_egui_input(window);
        let mut requests = OverlayRequests::default();
        let mut full_output = self.ctx.run_pass(raw_input, |ctx| {
            egui::Window::new("Debug").show(ctx, |ui| {
                ui.label(format!("FPS: {}", stats.fps));
                ui.label(format!("Memory: {} MB", stats.memory_kb / 1024));
                ui.label(format!("Backend: {backend_name}"));
                ui.separator();

                ui.label("Frame rate:");
                let mut vsync = stats.vsync;
                if ui.checkbox(&mut vsync, "VSync").changed() {
                    requests.vsync = Some(vsync);
                }
                let mut fps_limit = stats.fps_limit;
                ui.horizontal(|ui| {
                    if ui.selectable_label(fps_limit == 0, "Unlimited").clicked() {
                        fps_limit = 0;
                    }
                    for preset in [60u32, 144, 240] {
                        if ui
                            .selectable_label(fps_limit == preset, preset.to_string())
                            .clicked()
                        {
                            fps_limit = preset;
                        }
                    }
                });
                ui.add(egui::Slider::new(&mut fps_limit, 0..=500).text("cap (0 = unlimited)"));
                if fps_limit != stats.fps_limit {
                    requests.fps_limit = Some(fps_limit);
                }

                ui.separator();
                ui.label("Draw distance (tiles):");
                let mut draw_distance = stats.draw_distance;
                let response = ui.add(egui::Slider::new(
                    &mut draw_distance,
                    0..=stats.draw_distance_max,
                ));
                let committed = response.drag_stopped()
                    || (response.changed() && !response.dragged());
                if committed && draw_distance != stats.draw_distance {
                    requests.draw_distance = Some(draw_distance);
                }

                ui.separator();
                let mut gpu = stats.gpu;
                extended_settings_ui(ui, stats, &mut gpu);
                if gpu != stats.gpu {
                    requests.gpu = Some(gpu);
                }

                ui.separator();
                ui.label("Switch renderer:");
                for (choice, name) in stats.backends {
                    if ui.button(*name).clicked() {
                        requests.backend = Some(*choice);
                    }
                }
            });
        });
        self.requests = requests;
        self.state
            .handle_platform_output(window, full_output.platform_output);

        let tris = self
            .ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);
        for (id, deltas) in &full_output.textures_delta.set {
            for delta in deltas {
                self.renderer.update_texture(device, queue, *id, delta);
            }
        }
        let screen_descriptor = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [width, height],
            pixels_per_point: full_output.pixels_per_point,
        };
        self.renderer
            .update_buffers(device, queue, encoder, &tris, &screen_descriptor);

        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("egui_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let mut pass = pass.forget_lifetime();
            self.renderer.render(&mut pass, &tris, &screen_descriptor);
        }
        for id in &full_output.textures_delta.free {
            self.renderer.free_texture(id);
        }
        // Both halves of the delta have been handed to the renderer above, but they were read by
        // reference, so the delta still counts as unapplied - epaint asserts on dropping one of
        // those, which would fire the moment this overlay is opened in a debug build.
        full_output.textures_delta.clear();
    }
}
