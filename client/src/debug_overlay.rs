use winit::event::WindowEvent;
use winit::window::Window;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BackendChoice {
    Primary,
    Secondary,
    Software,
}

pub struct DebugOverlay {
    ctx: egui::Context,
    state: egui_winit::State,
    renderer: egui_wgpu::Renderer,
    visible: bool,
    switch_request: Option<BackendChoice>,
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
            switch_request: None,
        }
    }

    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }

    pub fn visible(&self) -> bool {
        self.visible
    }

    pub fn take_switch_request(&mut self) -> Option<BackendChoice> {
        self.switch_request.take()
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
        fps: i32,
        memory_kb: u64,
        backend_name: &str,
    ) {
        if !self.visible {
            return;
        }

        let raw_input = self.state.take_egui_input(window);
        let mut switch_request = None;
        let mut full_output = self.ctx.run_pass(raw_input, |ctx| {
            egui::Window::new("Debug").show(ctx, |ui| {
                ui.label(format!("FPS: {fps}"));
                ui.label(format!("Memory: {} MB", memory_kb / 1024));
                ui.label(format!("Backend: {backend_name}"));
                ui.separator();
                ui.label("Switch renderer:");
                if ui.button("Primary (Vulkan/Metal/DX12)").clicked() {
                    switch_request = Some(BackendChoice::Primary);
                }
                if ui.button("Secondary (GL/DX11)").clicked() {
                    switch_request = Some(BackendChoice::Secondary);
                }
                if ui.button("Software (CPU)").clicked() {
                    switch_request = Some(BackendChoice::Software);
                }
            });
        });
        self.switch_request = switch_request;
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
