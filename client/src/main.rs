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
use std::time::{Duration, Instant};

use net::{LoginOutcome, Session};

use config::ClientConfig;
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

const FRAME_INTERVAL: Duration = Duration::from_millis(20);

const LOGIN_HOST: &str = "127.0.0.1";
const LOGIN_PORT: u16 = 43594;

enum Presenter {
    Gpu(gpu::GpuPresenter),
    Software(Surface<Arc<Window>, Arc<Window>>),
}

struct RenderState {
    cache_dir: std::path::PathBuf,
    config: ClientConfig,
    low_memory: bool,
    presenter: Presenter,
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
    fn render(&mut self) {
        let now = Instant::now();
        let elapsed_ms = now
            .duration_since(self.last_render_instant)
            .as_millis()
            .max(1);
        self.fps = (1000 / elapsed_ms) as i32;
        self.last_render_instant = now;

        if let Some(capture) = &mut self.bench_capture {
            if let Some(summary) = capture.record(elapsed_ms) {
                println!("{summary}");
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
                    println!(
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
                    );
                    if gpu_active {
                        viewport_gpu_data = Some((
                            game_screen.take_viewport_triangles(),
                            game_screen.texel_textures(),
                        ));
                    }
                }
            } else if let Some(title_screen) = &mut self.title_screen {
                self.drawing_area.clear();
                title_screen.tick += 1;
                title_screen.draw(&mut self.drawing_area, self.login_receiver.is_some());
            }
        }

        match &mut self.presenter {
            Presenter::Gpu(presenter) => match viewport_gpu_data {
                Some((triangles, textures)) => {
                    presenter.present_with_viewport(&self.drawing_area.pixels, &triangles, &textures)
                }
                None => presenter.present(&self.drawing_area.pixels),
            },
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
        std::thread::spawn(move || {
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
            );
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
                        println!(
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
            println!("[net] disconnected");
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
            println!(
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
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let attributes = Window::default_attributes()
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
        let window = Arc::new(event_loop.create_window(attributes).unwrap());

        let low_memory = std::env::args().any(|arg| arg == "--lowmem");
        let presenter = match gpu::GpuPresenter::try_new(
            window.clone(),
            WIDTH as u32,
            HEIGHT as u32,
            4,
            4,
            screen::game_screen::VIEWPORT_WIDTH as u32,
            screen::game_screen::VIEWPORT_HEIGHT as u32,
            if low_memory { 64 } else { 128 },
        ) {
            Some(gpu_presenter) => {
                println!("[gpu] presenting via {}", gpu_presenter.backend_name);
                Presenter::Gpu(gpu_presenter)
            }
            None => {
                println!("[gpu] no usable adapter on any backend - falling back to software presentation");
                let context = Context::new(window.clone()).unwrap();
                let surface = Surface::new(&context, window.clone()).unwrap();
                Presenter::Software(surface)
            }
        };
        let cache_dir = Path::new("cache").to_path_buf();
        let bench_enabled = std::env::args().any(|arg| arg == "--bench");
        let config = ClientConfig::load(Path::new("config.txt"));
        let boot = BootSequence::new(
            &cache_dir,
            bench_enabled,
            low_memory,
            LOGIN_HOST,
            config.on_demand,
        );

        let state = Rc::new(RefCell::new(RenderState {
            cache_dir,
            config,
            low_memory,
            presenter,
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
            Rc::new(RefCell::new(move || render_state.borrow_mut().render())),
        );

        state.borrow_mut().render();
        window.set_visible(true);

        self.next_frame = Instant::now();
        self.window = Some(window);
        self.state = Some(state);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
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
                                println!("[bench] capturing 50 in-game frames...");
                                state.bench_capture = Some(crate::bench::InGameBench::new(50));
                            }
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

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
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

        let now = Instant::now();
        if now >= self.next_frame {
            if let Some(window) = &self.window {
                window.request_redraw();
            }
            self.next_frame = now + FRAME_INTERVAL;
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_frame));
    }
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

fn main() {
    let event_loop = EventLoop::new().unwrap();
    let mut app = App::new();
    event_loop.run_app(&mut app).unwrap();
}

#[cfg(windows)]
mod platform {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, GWLP_WNDPROC, GetWindowLongPtrW, KillTimer, SetTimer, SetWindowLongPtrW,
        WM_ENTERSIZEMOVE, WM_EXITSIZEMOVE, WM_TIMER,
    };
    use winit::window::Window;

    const DRAG_TIMER_ID: usize = 1;

    type WndProc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

    thread_local! {
        static REDRAW: RefCell<Option<Rc<RefCell<dyn FnMut()>>>> = const { RefCell::new(None) };
        static ORIGINAL_WNDPROC: Cell<isize> = const { Cell::new(0) };
    }

    // Windows blocks winit's event loop during a drag/resize modal loop, but a WM_TIMER still
    // fires inside it - subclass the window to render from WM_TIMER during drag/resize only.
    pub fn install_drag_timer(window: &Window, redraw: Rc<RefCell<dyn FnMut()>>) {
        let Ok(handle) = window.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return;
        };
        let hwnd = handle.hwnd.get() as HWND;

        REDRAW.with(|r| *r.borrow_mut() = Some(redraw));

        unsafe {
            let original = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
            ORIGINAL_WNDPROC.with(|o| o.set(original));
            SetWindowLongPtrW(hwnd, GWLP_WNDPROC, subclass_proc as *const () as isize);
        }
    }

    unsafe extern "system" fn subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_ENTERSIZEMOVE {
            unsafe {
                SetTimer(hwnd, DRAG_TIMER_ID, 20, None);
            }
        } else if msg == WM_EXITSIZEMOVE {
            unsafe {
                let _ = KillTimer(hwnd, DRAG_TIMER_ID);
            }
        } else if msg == WM_TIMER && wparam == DRAG_TIMER_ID {
            REDRAW.with(|r| {
                if let Some(redraw) = r.borrow().as_ref() {
                    (redraw.borrow_mut())();
                }
            });
            return 0;
        }

        let original = ORIGINAL_WNDPROC.with(|o| o.get());
        if original != 0 {
            unsafe {
                let proc: WndProc = std::mem::transmute(original);
                CallWindowProcW(Some(proc), hwnd, msg, wparam, lparam)
            }
        } else {
            0
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use std::cell::RefCell;
    use std::rc::Rc;

    use winit::window::Window;

    pub fn install_drag_timer(_window: &Window, _redraw: Rc<RefCell<dyn FnMut()>>) {}
}
