mod animation;
mod audio;
mod bench;
mod boot;
mod cache;
mod camera;
mod censor;
mod client_constants;
mod collection;
mod config;
mod culling_cluster;
mod debug_overlay;
mod definition;
mod game_object;
mod gfx;
mod gpu;
mod item;
mod menu;
mod model;
mod mouse_detection;
mod net;
mod ondemand;
mod ondemand_data;
mod platform;
mod projectile;
mod rand_util;
mod rasterizer;
mod region;
mod rs_image_producer;
mod rs_interface;
mod scene;
mod scene_object;
mod scene_tile;
mod screen;
mod skills;
mod skins;
mod stationary_graphic;
mod text_input;
mod util;

use boot::{BootSequence, GameAssets, StepOutcome};

use std::cell::RefCell;
use std::num::NonZeroU32;
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;

use platform::Instant;

use net::{LoginOutcome, Session};

use config::ClientConfig;
#[cfg(not(target_arch = "wasm32"))]
use softbuffer::{Context, Surface};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Icon, Window, WindowButtons, WindowId};

use gfx::DrawingArea;
use screen::{GameScreen, TitleScreen};

const WIDTH: i32 = 765;
const HEIGHT: i32 = 503;

const TICK_INTERVAL: Duration = Duration::from_millis(20);

const MAX_TICK_BACKLOG: Duration = Duration::from_millis(200);

const LOGIN_HOST: &str = "127.0.0.1";
const LOGIN_PORT: u16 = 43594;

enum Presenter {
    Gpu(gpu::GpuPresenter),
    #[cfg(not(target_arch = "wasm32"))]
    Software(Surface<Arc<Window>, Arc<Window>>),
    // In place for the moment between dropping the old presenter and building its replacement,
    // and for as long as the web build is still waiting for its adapter; render() still draws
    // the frame, it just has nowhere to present it.
    None,
}

#[cfg(not(target_arch = "wasm32"))]
fn software_presenter(window: &Arc<Window>) -> Presenter {
    let context = Context::new(window.clone()).unwrap();
    let surface = Surface::new(&context, window.clone()).unwrap();
    Presenter::Software(surface)
}

// There is no software blitter to fall back to in the browser, so a frame with no adapter has
// nowhere to go at all.
#[cfg(target_arch = "wasm32")]
fn software_presenter(_window: &Arc<Window>) -> Presenter {
    Presenter::None
}

async fn gpu_presenter(
    window: &Arc<Window>,
    backends: wgpu::Backends,
    texture_array_size: u32,
    gpu_settings: config::GpuSettings,
) -> Option<gpu::GpuPresenter> {
    gpu::GpuPresenter::try_with_backends(
        window.clone(),
        WIDTH as u32,
        HEIGHT as u32,
        4,
        4,
        screen::game_screen::VIEWPORT_WIDTH as u32,
        screen::game_screen::VIEWPORT_HEIGHT as u32,
        texture_array_size,
        backends,
        gpu_settings,
    )
    .await
}

// Waits for the adapter on the spot. Only the desktop may: see App::resumed for how the web
// build gets its presenter without blocking.
#[cfg(not(target_arch = "wasm32"))]
fn create_presenter_now(
    window: &Arc<Window>,
    choice: Option<debug_overlay::BackendChoice>,
    texture_array_size: u32,
    gpu_settings: config::GpuSettings,
) -> (Presenter, debug_overlay::BackendChoice) {
    platform::block_on(create_presenter(window, choice, texture_array_size, gpu_settings))
}

// `choice` of None means "whatever works": primary backends first, then secondary, then the
// software blitter. Returns the choice actually in use, which differs from the request whenever
// the requested backend has no usable adapter.
async fn create_presenter(
    window: &Arc<Window>,
    choice: Option<debug_overlay::BackendChoice>,
    texture_array_size: u32,
    gpu_settings: config::GpuSettings,
) -> (Presenter, debug_overlay::BackendChoice) {
    use debug_overlay::BackendChoice;
    match choice {
        Some(BackendChoice::Software) => {
            platform::log(&format!("[gpu] software presentation"));
            (software_presenter(window), BackendChoice::Software)
        }
        Some(choice) => {
            let backends = match choice {
                BackendChoice::Primary => wgpu::Backends::PRIMARY,
                BackendChoice::Secondary => wgpu::Backends::SECONDARY,
                BackendChoice::Software => unreachable!(),
            };
            match gpu_presenter(window, backends, texture_array_size, gpu_settings).await {
                Some(presenter) => {
                    platform::log(&format!("[gpu] presenting via {}", presenter.backend_name));
                    (Presenter::Gpu(presenter), choice)
                }
                None => {
                    platform::log(
                        "[gpu] requested backend unavailable - falling back to software presentation",
                    );
                    (software_presenter(window), BackendChoice::Software)
                }
            }
        }
        None => {
            // Only the backend the browser has is attempted, because the first attempt takes
            // the canvas' one drawing context with it whether it succeeds or not.
            #[cfg(target_arch = "wasm32")]
            let attempts = if platform::webgpu_available().await {
                [(BackendChoice::Primary, wgpu::Backends::BROWSER_WEBGPU)]
            } else {
                platform::log("[gpu] no WebGPU in this browser - using WebGL");
                [(BackendChoice::Secondary, wgpu::Backends::GL)]
            };
            #[cfg(not(target_arch = "wasm32"))]
            let attempts = [
                (BackendChoice::Primary, wgpu::Backends::PRIMARY),
                (BackendChoice::Secondary, wgpu::Backends::SECONDARY),
            ];
            for (choice, backends) in attempts {
                if let Some(presenter) =
                    gpu_presenter(window, backends, texture_array_size, gpu_settings).await
                {
                    platform::log(&format!("[gpu] presenting via {}", presenter.backend_name));
                    return (Presenter::Gpu(presenter), choice);
                }
            }
            platform::log("[gpu] no usable adapter on any backend - falling back to software presentation");
            (software_presenter(window), BackendChoice::Software)
        }
    }
}

struct RenderState {
    window: Arc<Window>,
    cache_dir: std::path::PathBuf,
    config: ClientConfig,
    low_memory: bool,
    presenter: Presenter,
    backend_choice: debug_overlay::BackendChoice,
    texture_array_size: u32,
    // Requested from the overlay (or F12 while on software) and applied between frames by
    // App::apply_pending_switch, never from inside render().
    pending_switch: Option<debug_overlay::BackendChoice>,
    // Kept outside the presenter so it survives a backend swap.
    overlay_visible: bool,
    drawing_area: DrawingArea,
    boot: Option<BootSequence>,
    title_screen: Option<TitleScreen>,
    game_assets: Option<GameAssets>,
    game_screen: Option<GameScreen>,
    login_receiver: Option<mpsc::Receiver<LoginOutcome>>,
    pending_username: Option<String>,
    session: Option<Session>,
    idle_ticks: i32,
    last_click_time: Instant,
    // Currently inert (no reconnect-on-drop support yet).
    idle_logout: i32,
    fps: i32,
    last_render_instant: Instant,
    fps_sample_instant: Instant,
    fps_sample_frames: u32,
    fps_limit: u32,
    vsync: bool,
    draw_distance: i32,
    draw_distance_max: i32,
    tick_accumulator: Duration,
    last_tick_instant: Instant,
    last_player_count: usize,
    last_npc_count: usize,
    // Held-state for the 4 camera-rotate arrow keys, tracked individually instead of Java's
    // full 128-entry keyStatus array.
    arrow_left: bool,
    arrow_right: bool,
    arrow_up: bool,
    arrow_down: bool,
    // Mirrors App's own cursor_x/cursor_y, kept here for render() to read each frame.
    cursor_x: i32,
    cursor_y: i32,
    // Armed by F9 while in-game; see bench::InGameBench.
    bench_capture: Option<crate::bench::InGameBench>,
}

impl RenderState {
    fn next_tick_instant(&self) -> Instant {
        self.last_tick_instant + TICK_INTERVAL.saturating_sub(self.tick_accumulator)
    }

    fn run_due_ticks(&mut self) {
        // The desktop reads packets on a thread of its own. The browser has none to give, so
        // whatever the bridge has delivered is taken here instead, before the tick that reads it.
        #[cfg(target_arch = "wasm32")]
        if let Some(session) = &self.session {
            session.pump();
        }
        if self.boot.is_some() {
            return;
        }
        let now = Instant::now();
        self.tick_accumulator += now.duration_since(self.last_tick_instant);
        self.last_tick_instant = now;
        if self.tick_accumulator > MAX_TICK_BACKLOG {
            self.tick_accumulator = MAX_TICK_BACKLOG;
        }
        while self.tick_accumulator >= TICK_INTERVAL {
            self.tick_accumulator -= TICK_INTERVAL;
            self.tick_once();
        }
    }

    fn tick_once(&mut self) {
        self.update_login();

        if let Some(game_screen) = &mut self.game_screen {
            if let Some(session) = &self.session {
                let mut world = session.world.lock().unwrap();
                game_screen.sample_mouse(self.cursor_x, self.cursor_y);
                game_screen.tick(&mut world, session, self.cursor_x, self.cursor_y);
                game_screen.update_camera_moved_packet(
                    self.arrow_left,
                    self.arrow_right,
                    self.arrow_up,
                    self.arrow_down,
                    session,
                );
            }
        } else if let Some(title_screen) = &mut self.title_screen {
            title_screen.tick += 1;
        }
    }

    fn render(&mut self) {
        let now = Instant::now();
        let frame_time = now.duration_since(self.last_render_instant);
        self.last_render_instant = now;

        self.fps_sample_frames += 1;
        let sample_age = now.duration_since(self.fps_sample_instant);
        if sample_age >= Duration::from_millis(500) {
            self.fps = (self.fps_sample_frames as f64 / sample_age.as_secs_f64()).round() as i32;
            self.fps_sample_frames = 0;
            self.fps_sample_instant = now;
        }

        if let Some(capture) = &mut self.bench_capture {
            if let Some(summary) = capture.record(frame_time.as_millis().max(1)) {
                crate::client_log!("{summary}");
                self.bench_capture = None;
            }
        }

        if let Some(boot) = &mut self.boot {
            match boot.step() {
                StepOutcome::InProgress { percent, label } => {
                    boot.draw_progress(&mut self.drawing_area, percent, &label);
                }
                StepOutcome::Done => {
                    let boot = self.boot.take().unwrap();
                    let (title_screen, game_assets) = boot.finish();
                    crate::client_log!(
                        "[bench] models {}/{} animations {}/{} maps {}/{} midi {}",
                        game_assets.models_fetched,
                        game_assets.models_requested,
                        game_assets.animations_fetched,
                        game_assets.animations_requested,
                        game_assets.maps_fetched,
                        game_assets.maps_requested,
                        game_assets.midi_fetched
                    );
                    self.title_screen = Some(title_screen);
                    self.game_assets = Some(game_assets);
                }
            }
        }

        let gpu_active = matches!(self.presenter, Presenter::Gpu(_));
        let mut viewport_gpu_data = None;
        if self.boot.is_none() {
            let delta_ticks =
                (frame_time.as_secs_f64() / TICK_INTERVAL.as_secs_f64()).clamp(0.0, 4.0);

            if let Some(game_screen) = &mut self.game_screen {
                // Ground blending can only be built into a scene the gpu is going to draw, so
                // the scene build has to know which presenter is in use (see GameScreen).
                game_screen.set_gpu_renderer_active(gpu_active);
                if let Some(session) = &self.session {
                    let mut world = session.world.lock().unwrap();
                    game_screen.draw(
                        &mut self.drawing_area,
                        &mut world,
                        self.arrow_left,
                        self.arrow_right,
                        self.arrow_up,
                        self.arrow_down,
                        self.cursor_x,
                        self.cursor_y,
                        session.rights,
                        self.fps,
                        session,
                        gpu_active,
                        delta_ticks,
                    );
                    if gpu_active {
                        viewport_gpu_data =
                            Some((game_screen.texel_textures(), game_screen.palette_brightness()));
                    }
                }
            } else if let Some(title_screen) = &mut self.title_screen {
                self.drawing_area.clear();
                title_screen.draw(&mut self.drawing_area, self.login_receiver.is_some());
            }
        }

        let anti_aliasing_modes = match &self.presenter {
            Presenter::Gpu(presenter) => presenter.anti_aliasing_modes(),
            _ => vec![0],
        };
        let stats = debug_overlay::OverlayStats {
            backends: debug_overlay::BACKEND_CHOICES,
            fps: self.fps,
            memory_kb: crate::bench::working_set_kb(),
            fps_limit: self.fps_limit,
            vsync: self.vsync,
            draw_distance: self.draw_distance,
            draw_distance_max: self.draw_distance_max,
            gpu: self.config.gpu,
            anti_aliasing_modes,
        };
        let mut requests = debug_overlay::OverlayRequests::default();
        match &mut self.presenter {
            Presenter::Gpu(presenter) => {
                match viewport_gpu_data {
                    Some((textures, brightness)) => presenter.present_with_viewport(
                        &self.window,
                        &self.drawing_area.pixels,
                        self.game_screen
                            .as_ref()
                            .map(|screen| screen.viewport_triangles())
                            .unwrap_or_default(),
                        &textures,
                        brightness,
                        &stats,
                    ),
                    None => presenter.present(&self.window, &self.drawing_area.pixels, &stats),
                }
                requests = presenter.take_overlay_requests();
            }
            #[cfg(not(target_arch = "wasm32"))]
            Presenter::Software(surface) => {
                surface
                    .resize(
                        NonZeroU32::new(WIDTH as u32).unwrap(),
                        NonZeroU32::new(HEIGHT as u32).unwrap(),
                    )
                    .unwrap();
                let mut buffer = surface.buffer_mut().unwrap();
                for (dst, src) in buffer.iter_mut().zip(self.drawing_area.pixels.iter()) {
                    *dst = *src as u32;
                }
                buffer.present().unwrap();
            }
            Presenter::None => {}
        }

        if let Some(fps_limit) = requests.fps_limit {
            self.fps_limit = fps_limit;
        }
        if let Some(draw_distance) = requests.draw_distance {
            self.draw_distance = draw_distance.clamp(0, self.draw_distance_max);
            if let Some(game_screen) = &mut self.game_screen {
                game_screen.set_draw_distance(self.draw_distance);
            }
        }
        if let Some(vsync) = requests.vsync {
            self.vsync = vsync;
            if let Presenter::Gpu(presenter) = &mut self.presenter {
                presenter.set_vsync(vsync);
            }
        }
        if let Some(gpu_settings) = requests.gpu {
            let gpu_settings = gpu_settings.clamped();
            self.config.gpu = gpu_settings;
            if let Presenter::Gpu(presenter) = &mut self.presenter {
                presenter.apply_settings(&gpu_settings);
            }
            if let Some(game_screen) = &mut self.game_screen {
                game_screen.set_gpu_settings(gpu_settings);
            }
        }
        if requests.backend.is_some() {
            self.pending_switch = requests.backend;
        }
    }

    fn toggle_debug_overlay(&mut self) {
        self.overlay_visible = !self.overlay_visible;
        match &mut self.presenter {
            Presenter::Gpu(presenter) => presenter.set_overlay_visible(self.overlay_visible),
            // egui draws through wgpu, so there is no overlay to show while the software
            // blitter is presenting - asking for it swaps back to a GPU backend first.
            _ => {
                if self.overlay_visible {
                    self.pending_switch = Some(debug_overlay::BackendChoice::Primary);
                }
            }
        }
    }

    fn handle_overlay_event(&mut self, event: &WindowEvent) -> bool {
        match &mut self.presenter {
            Presenter::Gpu(presenter) if presenter.overlay_visible() => {
                presenter.handle_overlay_event(&self.window, event)
            }
            _ => false,
        }
    }

    fn start_login(&mut self, username: String, password: String) {
        self.pending_username = Some(username.clone());
        let (sender, receiver) = mpsc::channel();
        let low_memory = self.low_memory;
        let game_assets = self
            .game_assets
            .as_mut()
            .expect("game assets must be loaded before login starts");
        let censor_data = game_assets.censor_data.clone();
        let animation_sequences = game_assets.animation_sequences.clone();
        let uid = game_assets.uid;
        let item_definition_index = game_assets.item_definition_index.clone();
        // Taken (not cloned) before the login thread starts, so World is constructed with the
        // interface tree already in place instead of racing the reader thread to populate it.
        let rs_interfaces = std::mem::take(&mut game_assets.rs_interfaces);
        // A thread on the desktop, a task in the browser. Either way the handshake runs away
        // from the client's own loop and the outcome comes back through the channel.
        platform::spawn_login(async move {
            let outcome = net::login_with_mode(
                LOGIN_HOST,
                LOGIN_PORT,
                &username,
                &password,
                false,
                low_memory,
                censor_data,
                animation_sequences,
                uid,
                item_definition_index,
                rs_interfaces,
            )
            .await;
            let _ = sender.send(outcome);
        });
        self.login_receiver = Some(receiver);
    }

    // Sent directly from the click event instead of polled once per tick.
    fn send_click_packet(&mut self, x: i32, y: i32, right_click: bool) {
        let Some(session) = &self.session else { return };
        let now = Instant::now();
        let time_difference = ((now - self.last_click_time).as_millis() / 50).min(4095) as i32;
        self.last_click_time = now;
        session.send_click(time_difference, right_click, x, y);
    }

    fn update_login(&mut self) {
        if let Some(title_screen) = &mut self.title_screen {
            if let Some((username, password)) = title_screen.pending_login.take() {
                self.start_login(username, password);
            }
        }

        if let Some(receiver) = &self.login_receiver {
            if let Ok(outcome) = receiver.try_recv() {
                self.login_receiver = None;
                match outcome {
                    LoginOutcome::Success(session) => {
                        crate::client_log!(
                            "[net] logged in, rights={} flagged={}",
                            session.rights, session.flagged
                        );
                        self.idle_ticks = 0;
                        self.session = Some(session);
                        if let Some(assets) = self.game_assets.take() {
                            let player_name = self.pending_username.take().unwrap_or_default();
                            self.game_screen = Some(GameScreen::new(
                                &self.cache_dir,
                                assets,
                                player_name,
                                self.config.hide_roofs,
                                self.config.extended_map_chunks,
                                self.draw_distance,
                                self.config.gpu,
                            ));
                        }
                    }
                    LoginOutcome::Failed { message1, message2 } => {
                        if let Some(title_screen) = &mut self.title_screen {
                            title_screen.login_message_1 = message1;
                            title_screen.login_message_2 = message2;
                        }
                    }
                }
            }
        }

        let Some(session) = &self.session else { return };
        if !session.is_connected() {
            crate::client_log!("[net] disconnected");
            // Reclaim the interface tree before World is dropped - it was moved out of
            // GameAssets on login, so without this a relogin would start with none at all.
            let rs_interfaces = std::mem::take(&mut session.world.lock().unwrap().rs_interfaces);
            self.session = None;
            // The OS MIDI player is alias-keyed, not tied to GameScreen's lifetime, so dropping
            // it alone wouldn't silence it.
            if let Some(game_screen) = self.game_screen.take() {
                game_screen.stop_midi();
                // GameScreen owns the loaded caches outright, so reclaim them instead of
                // dropping them - otherwise the next login panics with none left to reuse.
                let mut assets = game_screen.assets;
                assets.rs_interfaces = rs_interfaces;
                self.game_assets = Some(assets);
            }
            if let Some(title_screen) = &mut self.title_screen {
                title_screen.login_message_1.clear();
                title_screen.login_message_2 = "Disconnected from server.".to_string();
                title_screen.login_screen_state = 0;
                title_screen.welcome_screen_raised = true;
            }
            return;
        }

        self.idle_ticks += 1;
        if self.idle_ticks > 4500 {
            self.idle_ticks -= 500;
            self.idle_logout = 250;
            session.send_idle_keepalive();
        }
        if self.idle_logout > 0 {
            self.idle_logout -= 1;
        }
        session.tick_keepalive();

        let world = session.world.lock().unwrap();
        if world.local_player_count != self.last_player_count
            || world.npc_count != self.last_npc_count
        {
            self.last_player_count = world.local_player_count;
            self.last_npc_count = world.npc_count;
            crate::client_log!(
                "[net] nearby players: {}, nearby npcs: {}",
                self.last_player_count, self.last_npc_count
            );
        }
    }
}

struct App {
    window: Option<Arc<Window>>,
    state: Option<Rc<RefCell<RenderState>>>,
    cursor_x: i32,
    cursor_y: i32,
    next_frame: Instant,
}

impl App {
    fn new() -> Self {
        App {
            window: None,
            state: None,
            cursor_x: 0,
            cursor_y: 0,
            next_frame: Instant::now(),
        }
    }

    // wgpu's WGL backend makes the GL context current on the window as part of its own drop, so
    // it panics outright if the window went first - and on exit winit destroys the window before
    // App's fields are dropped. Releasing the presenter while the window is still alive keeps
    // teardown in the one order the GL backend tolerates.
    fn teardown_presenter(&self) {
        let Some(state) = &self.state else { return };
        let old = std::mem::replace(&mut state.borrow_mut().presenter, Presenter::None);
        if let Presenter::Gpu(presenter) = &old {
            presenter.wait_for_gpu_idle();
        }
        drop(old);
    }

    // Swaps the presenter in place, between frames, with no RefCell borrow held across the
    // teardown: releasing a DXGI/Vulkan surface can pump window messages, and anything that
    // re-enters window_event/render while RenderState is already mutably borrowed would panic.
    // The old presenter also has to be fully dropped before the replacement is built - its
    // swapchain owns the window surface, and a second one can't be created alongside it.
    // A canvas gives out one drawing context and never a second, so every switch here needs a
    // new canvas - the same bind-once problem the desktop has with GL and its window, and handled
    // the same way. The presenter that goes with it is built from a task, since the browser
    // cannot be made to wait for an adapter.
    #[cfg(target_arch = "wasm32")]
    fn apply_pending_switch(&mut self, event_loop: &ActiveEventLoop) {
        let Some(state) = self.state.clone() else {
            return;
        };
        let Some(choice) = state.borrow_mut().pending_switch.take() else {
            return;
        };
        let (texture_array_size, gpu_settings, overlay_visible, vsync) = {
            let state = state.borrow();
            if state.backend_choice == choice {
                return;
            }
            (
                state.texture_array_size,
                state.config.gpu,
                state.overlay_visible,
                state.vsync,
            )
        };

        // The old presenter owns the old canvas' context, so it goes first.
        let old = std::mem::replace(&mut state.borrow_mut().presenter, Presenter::None);
        if let Presenter::Gpu(presenter) = &old {
            presenter.wait_for_gpu_idle();
        }
        drop(old);
        platform::replace_canvas();

        let window = Arc::new(event_loop.create_window(window_attributes(None)).unwrap());
        state.borrow_mut().window = window.clone();
        self.window = Some(window.clone());

        let state = state.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let (mut presenter, backend_choice) =
                create_presenter(&window, Some(choice), texture_array_size, gpu_settings).await;
            if let Presenter::Gpu(presenter) = &mut presenter {
                presenter.set_overlay_visible(overlay_visible);
                presenter.set_vsync(vsync);
            }
            let mut state = state.borrow_mut();
            state.overlay_visible = overlay_visible && matches!(presenter, Presenter::Gpu(_));
            state.presenter = presenter;
            state.backend_choice = backend_choice;
            state.render();
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn apply_pending_switch(&mut self, event_loop: &ActiveEventLoop) {
        let Some(state) = self.state.clone() else {
            return;
        };
        let Some(choice) = state.borrow_mut().pending_switch.take() else {
            return;
        };
        let (mut window, texture_array_size, vsync, overlay_visible, gpu_settings) = {
            let state = state.borrow();
            if state.backend_choice == choice {
                return;
            }
            (
                state.window.clone(),
                state.texture_array_size,
                state.vsync,
                state.overlay_visible,
                state.config.gpu,
            )
        };

        let old = std::mem::replace(&mut state.borrow_mut().presenter, Presenter::None);
        if let Presenter::Gpu(presenter) = &old {
            presenter.wait_for_gpu_idle();
        }
        // wgpu's GL backend reaches the window through WGL, which calls SetPixelFormat on its
        // device context, and Win32 honours that only once per HWND - so GL insists on a window
        // nothing else has presented on, and leaves behind one that nothing else can present on.
        // Dropping the surface doesn't undo either half, so a GL switch (in or out) is the one
        // case that needs a brand new window, at the old one's position. Every other combination
        // - Vulkan/DX12 and the software blitter in any order - reuses the window untouched.
        // Either way the client itself keeps running: the server session, boot state, loaded
        // caches and the drawn frame all belong to RenderState, not to the window.
        let leaving_gl = matches!(&old, Presenter::Gpu(presenter) if presenter.backend == wgpu::Backend::Gl);
        let entering_gl = choice == debug_overlay::BackendChoice::Secondary;
        drop(old);

        if leaving_gl || entering_gl {
            crate::client_log!("[gpu] GL backend requires a fresh window - recreating it");
            let position = window.outer_position().ok();
            let new_window = Arc::new(
                event_loop
                    .create_window(window_attributes(position))
                    .unwrap(),
            );
            state.borrow_mut().window = new_window.clone();
            self.window = Some(new_window.clone());
            // Last two references to the old window, so this destroys its HWND.
            drop(window);
            window = new_window;
            platform::install_drag_timer(&window, {
                let render_state = state.clone();
                Rc::new(RefCell::new(move || drag_frame(&render_state)))
            });
        }

        let (mut presenter, backend_choice) =
            create_presenter_now(&window, Some(choice), texture_array_size, gpu_settings);
        if let Presenter::Gpu(presenter) = &mut presenter {
            presenter.set_overlay_visible(overlay_visible);
            presenter.set_vsync(vsync);
        }

        {
            let mut state = state.borrow_mut();
            state.overlay_visible = overlay_visible && matches!(presenter, Presenter::Gpu(_));
            state.presenter = presenter;
            state.backend_choice = backend_choice;
        }
        // Paint through the new presenter before a replacement window is shown, so a switch
        // never flashes an empty window.
        state.borrow_mut().render();
        if leaving_gl || entering_gl {
            window.set_visible(true);
            window.focus_window();
        }
        window.request_redraw();
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let window = Arc::new(event_loop.create_window(window_attributes(None)).unwrap());

        let low_memory = std::env::args().any(|arg| arg == "--lowmem");
        let texture_array_size = if low_memory { 64 } else { 128 };
        let forced_backend = std::env::args().find_map(|arg| match arg.as_str() {
            "--force-primary" => Some(debug_overlay::BackendChoice::Primary),
            "--force-secondary" => Some(debug_overlay::BackendChoice::Secondary),
            "--force-software" => Some(debug_overlay::BackendChoice::Software),
            _ => None,
        });
        let cache_dir = Path::new("cache").to_path_buf();
        let bench_enabled = std::env::args().any(|arg| arg == "--bench");
        let config = ClientConfig::load(Path::new("config.txt"));
        crate::config::set_active_scene(config.extended_map_chunks);
        let (config_fps_limit, config_vsync) = (config.fps_limit, config.vsync);
        let config_gpu = config.gpu;
        let config_draw_distance =
            crate::config::resolve_draw_distance(config.extended_map_chunks, config.draw_distance);
        let config_draw_distance_max = crate::config::max_draw_distance(config.extended_map_chunks);
        #[cfg(not(target_arch = "wasm32"))]
        let (mut presenter, backend_choice) =
            create_presenter_now(&window, forced_backend, texture_array_size, config_gpu);
        // The adapter is asked for below, once there is a state for it to be installed into.
        #[cfg(target_arch = "wasm32")]
        let (mut presenter, backend_choice) = (
            Presenter::None,
            forced_backend.unwrap_or(debug_overlay::BackendChoice::Primary),
        );
        if let Presenter::Gpu(presenter) = &mut presenter {
            presenter.set_vsync(config_vsync);
        }
        let boot = BootSequence::new(
            &cache_dir,
            bench_enabled,
            low_memory,
            LOGIN_HOST,
            config.on_demand,
            crate::config::scene_size(config.extended_map_chunks),
        );

        let state = Rc::new(RefCell::new(RenderState {
            window: window.clone(),
            cache_dir,
            config,
            low_memory,
            presenter,
            backend_choice,
            texture_array_size,
            pending_switch: None,
            overlay_visible: false,
            drawing_area: DrawingArea::new(WIDTH, HEIGHT),
            boot: Some(boot),
            title_screen: None,
            game_assets: None,
            game_screen: None,
            login_receiver: None,
            pending_username: None,
            session: None,
            idle_ticks: 0,
            idle_logout: 0,
            fps: 0,
            last_render_instant: Instant::now(),
            fps_sample_instant: Instant::now(),
            fps_sample_frames: 0,
            fps_limit: config_fps_limit,
            vsync: config_vsync,
            draw_distance: config_draw_distance,
            draw_distance_max: config_draw_distance_max,
            tick_accumulator: Duration::ZERO,
            last_tick_instant: Instant::now(),
            last_click_time: Instant::now(),
            last_player_count: 0,
            last_npc_count: 0,
            arrow_left: false,
            arrow_right: false,
            arrow_up: false,
            arrow_down: false,
            cursor_x: 0,
            cursor_y: 0,
            bench_capture: None,
        }));

        let render_state = state.clone();
        platform::install_drag_timer(
            &window,
            Rc::new(RefCell::new(move || drag_frame(&render_state))),
        );

        #[cfg(target_arch = "wasm32")]
        {
            let state = state.clone();
            let window = window.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let (mut presenter, backend_choice) =
                    create_presenter(&window, forced_backend, texture_array_size, config_gpu).await;
                if let Presenter::Gpu(presenter) = &mut presenter {
                    presenter.set_vsync(config_vsync);
                }
                let mut state = state.borrow_mut();
                state.presenter = presenter;
                state.backend_choice = backend_choice;
                state.render();
            });
        }

        state.borrow_mut().render();
        window.set_visible(true);

        self.next_frame = Instant::now();
        self.window = Some(window);
        self.state = Some(state);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if let Some(state) = &self.state {
            if state.borrow_mut().handle_overlay_event(&event) {
                return;
            }
        }
        match event {
            WindowEvent::CloseRequested => {
                self.teardown_presenter();
                event_loop.exit();
            }
            // winit's Focused event is already edge-triggered, unlike Java's awtFocus/
            // windowFocused polling, so no extra state is needed.
            WindowEvent::Focused(focused) => {
                if let Some(state) = &self.state {
                    let mut state = state.borrow_mut();
                    if let Some(session) = &state.session {
                        session.send_window_focus(focused);
                    }
                    if !focused {
                        state.arrow_left = false;
                        state.arrow_right = false;
                        state.arrow_up = false;
                        state.arrow_down = false;
                        if let Some(game_screen) = &mut state.game_screen {
                            game_screen.ctrl_held = false;
                        }
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_x = position.x as i32;
                self.cursor_y = position.y as i32;
                if let Some(state) = &self.state {
                    let mut state = state.borrow_mut();
                    state.cursor_x = self.cursor_x;
                    state.cursor_y = self.cursor_y;
                    // winit reports move and drag through the same event.
                    state.idle_ticks = 0;
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.cursor_x = -1;
                self.cursor_y = -1;
                if let Some(state) = &self.state {
                    let mut state = state.borrow_mut();
                    state.cursor_x = -1;
                    state.cursor_y = -1;
                    state.idle_ticks = 0;
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(state) = &self.state {
                    let mut state_ref = state.borrow_mut();
                    let state = &mut *state_ref;
                    state.idle_ticks = 0;
                    if state.game_screen.is_some() {
                        state.send_click_packet(self.cursor_x, self.cursor_y, false);
                    }
                    if let (Some(game_screen), Some(session)) =
                        (&mut state.game_screen, &state.session)
                    {
                        game_screen.left_mouse_held = true;
                        let mut world = session.world.lock().unwrap();
                        game_screen.handle_click(self.cursor_x, self.cursor_y, &mut world, session);
                    } else if let Some(title_screen) = &mut state.title_screen {
                        title_screen.handle_click(self.cursor_x, self.cursor_y);
                    }
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(state) = &self.state {
                    let mut state_ref = state.borrow_mut();
                    let state = &mut *state_ref;
                    state.idle_ticks = 0;
                    if let (Some(game_screen), Some(session)) =
                        (&mut state.game_screen, &state.session)
                    {
                        game_screen.left_mouse_held = false;
                        let mut world = session.world.lock().unwrap();
                        game_screen.handle_drag_release(
                            self.cursor_x,
                            self.cursor_y,
                            &mut world,
                            session,
                            session.rights,
                        );
                    }
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => {
                if let Some(state) = &self.state {
                    let mut state = state.borrow_mut();
                    state.idle_ticks = 0;
                    if state.game_screen.is_some() {
                        state.send_click_packet(self.cursor_x, self.cursor_y, true);
                    }
                    if let Some(game_screen) = &mut state.game_screen {
                        game_screen.handle_right_click(self.cursor_x, self.cursor_y);
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let scroll_y = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(position) => (position.y / 20.0) as f32,
                };
                if let Some(state) = &self.state {
                    let mut state = state.borrow_mut();
                    let (minimap_zoom, world_zoom) = (
                        state.config.minimap_scroll_zoom,
                        state.config.world_scroll_zoom,
                    );
                    if minimap_zoom || world_zoom {
                        if let Some(game_screen) = &mut state.game_screen {
                            game_screen.handle_mouse_wheel(
                                self.cursor_x,
                                self.cursor_y,
                                scroll_y,
                                minimap_zoom,
                                world_zoom,
                            );
                        }
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let pressed = event.state == ElementState::Pressed;
                if let Some(state) = &self.state {
                    state.borrow_mut().idle_ticks = 0;
                }
                if let Key::Named(named) = &event.logical_key {
                    if matches!(
                        named,
                        NamedKey::ArrowLeft
                            | NamedKey::ArrowRight
                            | NamedKey::ArrowUp
                            | NamedKey::ArrowDown
                    ) {
                        if let Some(state) = &self.state {
                            let mut state = state.borrow_mut();
                            match named {
                                NamedKey::ArrowLeft => state.arrow_left = pressed,
                                NamedKey::ArrowRight => state.arrow_right = pressed,
                                NamedKey::ArrowUp => state.arrow_up = pressed,
                                NamedKey::ArrowDown => state.arrow_down = pressed,
                                _ => {}
                            }
                        }
                    } else if *named == NamedKey::F9 && pressed {
                        if let Some(state) = &self.state {
                            let mut state = state.borrow_mut();
                            if state.game_screen.is_some() && state.bench_capture.is_none() {
                                crate::client_log!("[bench] capturing 50 in-game frames...");
                                state.bench_capture = Some(crate::bench::InGameBench::new(50));
                            }
                        }
                    } else if *named == NamedKey::F12 && pressed {
                        if let Some(state) = &self.state {
                            state.borrow_mut().toggle_debug_overlay();
                        }
                    } else if *named == NamedKey::Control {
                        if let Some(state) = &self.state {
                            let mut state = state.borrow_mut();
                            if let Some(game_screen) = &mut state.game_screen {
                                game_screen.ctrl_held = pressed;
                            }
                        }
                    }
                }
                if pressed {
                    if let Some(character) =
                        key_to_character(&event.logical_key, event.text.as_deref())
                    {
                        if let Some(state) = &self.state {
                            let mut state = state.borrow_mut();
                            let state = &mut *state;
                            if let Some(game_screen) = &mut state.game_screen {
                                if let Some(session) = &state.session {
                                    let mut world = session.world.lock().unwrap();
                                    game_screen.handle_character(character, &mut world, session);
                                }
                            } else if let Some(title_screen) = &mut state.title_screen {
                                title_screen.handle_character(character);
                            }
                        }
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                if let Some(state) = &self.state {
                    state.borrow_mut().render();
                }
            }
            _ => {}
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.teardown_presenter();
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.apply_pending_switch(event_loop);

        // Drive boot.step() as fast as its stages run rather than at the normal frame interval.
        let booting = self
            .state
            .as_ref()
            .is_some_and(|state| state.borrow().boot.is_some());
        if booting {
            if let Some(window) = &self.window {
                window.request_redraw();
            }
            event_loop.set_control_flow(ControlFlow::Poll);
            return;
        }

        let Some(state) = &self.state else { return };
        let (fps_limit, next_tick) = {
            let mut state = state.borrow_mut();
            state.run_due_ticks();
            (state.fps_limit, state.next_tick_instant())
        };

        let now = Instant::now();
        if fps_limit == 0 {
            if let Some(window) = &self.window {
                window.request_redraw();
            }
            event_loop.set_control_flow(ControlFlow::Poll);
            return;
        }

        let frame_interval = Duration::from_secs_f64(1.0 / fps_limit as f64);
        if now >= self.next_frame {
            if let Some(window) = &self.window {
                window.request_redraw();
            }
            self.next_frame = (self.next_frame + frame_interval).max(now);
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_frame.min(next_tick)));
    }
}

fn drag_frame(state: &Rc<RefCell<RenderState>>) {
    let mut state = state.borrow_mut();
    state.run_due_ticks();
    state.render();
}

// Created hidden in both cases: at startup the first frame is drawn before the window is shown,
// and a window replaced mid-session is shown only once the new presenter has painted into it.
fn window_attributes(
    position: Option<winit::dpi::PhysicalPosition<i32>>,
) -> winit::window::WindowAttributes {
    let mut attributes = Window::default_attributes()
        .with_title("317 Runescape")
        // Physical, not logical - everything else assumes 1 window pixel == 1 drawing_area
        // pixel, which a logical size would desync under DPI scaling.
        .with_inner_size(winit::dpi::PhysicalSize::new(WIDTH as u32, HEIGHT as u32))
        .with_resizable(false)
        // `with_resizable(false)` alone leaves the maximize button clickable, which would
        // change the window size this fixed-size renderer assumes - disable it too.
        .with_enabled_buttons(WindowButtons::MINIMIZE | WindowButtons::CLOSE)
        .with_window_icon(load_icon())
        .with_visible(false);
    if let Some(position) = position {
        attributes = attributes.with_position(position);
    }
    // winit builds its own canvas and leaves attaching it to the page to the caller, so the
    // client takes the one already on the page instead - the one the page has sized and styled.
    #[cfg(target_arch = "wasm32")]
    {
        use winit::platform::web::WindowAttributesExtWebSys;
        attributes = attributes
            .with_canvas(platform::page_canvas())
            .with_visible(true);
    }
    attributes
}

fn load_icon() -> Option<Icon> {
    let bytes = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icon.png"));
    let image = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = image.dimensions();
    Icon::from_rgba(image.into_raw(), width, height).ok()
}

fn key_to_character(key: &Key, text: Option<&str>) -> Option<i32> {
    match key {
        Key::Named(NamedKey::Backspace) => Some(8),
        Key::Named(NamedKey::Delete) => Some(8),
        Key::Named(NamedKey::Tab) => Some(9),
        Key::Named(NamedKey::Enter) => Some(10),
        Key::Named(NamedKey::Space) => Some(32),
        Key::Named(NamedKey::Home) => Some(1000),
        Key::Named(NamedKey::End) => Some(1001),
        Key::Named(NamedKey::PageUp) => Some(1002),
        Key::Named(NamedKey::PageDown) => Some(1003),
        Key::Named(NamedKey::F1) => Some(1008),
        Key::Named(NamedKey::F2) => Some(1009),
        Key::Named(NamedKey::F3) => Some(1010),
        Key::Named(NamedKey::F4) => Some(1011),
        Key::Named(NamedKey::F5) => Some(1012),
        Key::Named(NamedKey::F6) => Some(1013),
        Key::Named(NamedKey::F7) => Some(1014),
        Key::Named(NamedKey::F8) => Some(1015),
        Key::Named(NamedKey::F9) => Some(1016),
        Key::Named(NamedKey::F10) => Some(1017),
        Key::Named(NamedKey::F11) => Some(1018),
        Key::Named(NamedKey::F12) => Some(1019),
        Key::Character(_) => text.and_then(|t| t.chars().next()).map(|c| c as i32),
        _ => None,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    let event_loop = EventLoop::new().unwrap();
    let mut app = App::new();
    event_loop.run_app(&mut app).unwrap();
}

// The web client starts the same way, one step later: the cache it reads is on the far side of
// a network fetch, and run_app would have to block the one thread the browser has to wait for
// it. spawn_app hands the event loop to the browser instead and returns.
#[cfg(target_arch = "wasm32")]
fn main() {
    console_error_panic_hook::set_once();
    wasm_bindgen_futures::spawn_local(async {
        platform::set_status("Loading cache...");
        if !platform::fetch_cache().await {
            platform::set_status("Could not load the cache. Is the bridge running?");
            return;
        }
        platform::set_status("");

        use winit::platform::web::EventLoopExtWebSys;
        let event_loop = EventLoop::new().unwrap();
        event_loop.spawn_app(App::new());
    });
}
