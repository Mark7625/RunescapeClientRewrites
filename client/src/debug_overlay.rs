use winit::event::WindowEvent;
use winit::window::Window;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BackendChoice {
    Primary,
    Secondary,
    Software,
}

pub struct OverlayStats {
    pub fps: i32,
    pub memory_kb: u64,
    pub fps_limit: u32,
    pub vsync: bool,
    pub draw_distance: i32,
    pub draw_distance_max: i32,
}

#[derive(Default)]
pub struct OverlayRequests {
    pub backend: Option<BackendChoice>,
    pub vsync: Option<bool>,
    pub fps_limit: Option<u32>,
    pub draw_distance: Option<i32>,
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
                ui.label("Switch renderer:");
                if ui.button("Primary (Vulkan/Metal/DX12)").clicked() {
                    requests.backend = Some(BackendChoice::Primary);
                }
                if ui.button("Secondary (GL/DX11)").clicked() {
                    requests.backend = Some(BackendChoice::Secondary);
                }
                if ui.button("Software (CPU)").clicked() {
                    requests.backend = Some(BackendChoice::Software);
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
