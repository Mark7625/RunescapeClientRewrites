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
mod item;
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
mod rs_socket;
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

// Matches RSApplet's default delayTime of 20ms (50 ticks/sec).
const FRAME_INTERVAL: Duration = Duration::from_millis(20);

const LOGIN_HOST: &str = "127.0.0.1";
const LOGIN_PORT: u16 = 43594;

struct RenderState {
    cache_dir: std::path::PathBuf,
    config: ClientConfig,
    surface: Surface<Rc<Window>, Rc<Window>>,
    drawing_area: DrawingArea,
    boot: Option<BootSequence>,
    title_screen: Option<TitleScreen>,
    game_assets: Option<GameAssets>,
    game_screen: Option<GameScreen>,
    login_receiver: Option<mpsc::Receiver<LoginOutcome>>,
    pending_username: Option<String>,
    session: Option<Session>,
    idle_ticks: i32,
    last_player_count: usize,
    last_npc_count: usize,
    // Held-state for the 4 camera-rotate arrow keys (RSApplet.java's keyStatus[1..4]).
    arrow_left: bool,
    arrow_right: bool,
    arrow_up: bool,
    arrow_down: bool,
    // Mirrors App's own cursor_x/cursor_y - kept here too since RenderState::render() (called
    // both from the normal redraw path and the Windows drag-timer closure) has no other way to
    // reach the current mouse position each frame (see WorldController::update_cursor_position's
    // own doc comment on why this needs to be live every frame, not just on click).
    cursor_x: i32,
    cursor_y: i32,
}

impl RenderState {
    fn render(&mut self) {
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

        if self.boot.is_none() {
            self.update_login();

            if let Some(game_screen) = &mut self.game_screen {
                // Unlike the title screen, the game screen matches Java's persistent-canvas
                // model: panels only redraw (and get reblitted) when something dirties them, so
                // the buffer is deliberately never cleared here - see GameScreen::draw.
                if let Some(session) = &self.session {
                    let mut world = session.world.lock().unwrap();
                    game_screen.tick(&mut world);
                    game_screen.draw(
                        &mut self.drawing_area,
                        &mut world,
                        self.arrow_left,
                        self.arrow_right,
                        self.arrow_up,
                        self.arrow_down,
                        self.cursor_x,
                        self.cursor_y,
                    );
                    // (cursor_x/cursor_y above are RenderState's own fields, kept in sync with
                    // App's by window_event's CursorMoved handler.)
                }
            } else if let Some(title_screen) = &mut self.title_screen {
                self.drawing_area.clear();
                title_screen.tick += 1;
                title_screen.draw(&mut self.drawing_area, self.login_receiver.is_some());
            }
        }

        self.surface
            .resize(
                NonZeroU32::new(WIDTH as u32).unwrap(),
                NonZeroU32::new(HEIGHT as u32).unwrap(),
            )
            .unwrap();
        let mut buffer = self.surface.buffer_mut().unwrap();
        for (dst, src) in buffer.iter_mut().zip(self.drawing_area.pixels.iter()) {
            *dst = *src as u32;
        }
        buffer.present().unwrap();
    }

    fn start_login(&mut self, username: String, password: String) {
        self.pending_username = Some(username.clone());
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let outcome = net::login(LOGIN_HOST, LOGIN_PORT, &username, &password);
            let _ = sender.send(outcome);
        });
        self.login_receiver = Some(receiver);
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
                        if let Some(assets) = self.game_assets.as_mut() {
                            // Moves the already-parsed interface tree into the shared World so
                            // the network thread's widget-mutating packet handlers (SendString,
                            // set items, etc.) and GameScreen's draw/animate code operate on the
                            // same RSInterface tree - see World::rs_interfaces.
                            let mut world = session.world.lock().unwrap();
                            world.rs_interfaces = std::mem::take(&mut assets.rs_interfaces);
                        }
                        self.session = Some(session);
                        if let Some(assets) = self.game_assets.take() {
                            let player_name = self.pending_username.take().unwrap_or_default();
                            self.game_screen =
                                Some(GameScreen::new(&self.cache_dir, assets, player_name));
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
            self.session = None;
            self.game_screen = None;
            if let Some(title_screen) = &mut self.title_screen {
                title_screen.login_message_1.clear();
                title_screen.login_message_2 = "Disconnected from server.".to_string();
                title_screen.login_screen_state = 0;
            }
            return;
        }

        // Matches Client.java: super.idleTime++ ; if > 4500 fire the opcode-202 keepalive and
        // subtract 500 (not reset to 0) so it can fire again after another ~500 frames of
        // continued idling.
        self.idle_ticks += 1;
        if self.idle_ticks > 4500 {
            self.idle_ticks -= 500;
            session.send_idle_keepalive();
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
    window: Option<Rc<Window>>,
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
            .with_title("Jagex")
            // Physical, not logical - everything else (softbuffer surface size, cursor hit-test
            // coordinates, all the fixed pixel rects in title_screen.rs/game_screen.rs) assumes
            // 1 window pixel == 1 drawing_area pixel. A logical size here would leave the window
            // larger than our buffer under DPI scaling (e.g. 125%/150%), desyncing clicks from
            // what's actually drawn.
            .with_inner_size(winit::dpi::PhysicalSize::new(WIDTH as u32, HEIGHT as u32))
            .with_resizable(false)
            // `with_resizable(false)` alone only disables edge-dragging (removes WS_THICKFRAME) -
            // the title bar's maximize button stays clickable, and maximizing changes the actual
            // window/client size regardless of the fixed WIDTH/HEIGHT buffer this whole renderer
            // assumes. Nothing here handles WindowEvent::Resized (there's nothing to resize to -
            // every pixel rect in title_screen.rs/game_screen.rs is hardcoded against WIDTH/HEIGHT,
            // matching the real Java applet's own fixed-size browser canvas), so disable the
            // maximize button entirely instead of trying to support a size this port was never
            // built to handle.
            .with_enabled_buttons(WindowButtons::MINIMIZE | WindowButtons::CLOSE)
            .with_window_icon(load_icon());
        let window = Rc::new(event_loop.create_window(attributes).unwrap());

        let context = Context::new(window.clone()).unwrap();
        let surface = Surface::new(&context, window.clone()).unwrap();
        let cache_dir = Path::new("cache").to_path_buf();
        let bench_enabled = std::env::args().any(|arg| arg == "--bench");
        let boot = BootSequence::new(&cache_dir, bench_enabled);
        let config = ClientConfig::load(Path::new("config.txt"));

        let state = Rc::new(RefCell::new(RenderState {
            cache_dir,
            config,
            surface,
            drawing_area: DrawingArea::new(WIDTH, HEIGHT),
            boot: Some(boot),
            title_screen: None,
            game_assets: None,
            game_screen: None,
            login_receiver: None,
            pending_username: None,
            session: None,
            idle_ticks: 0,
            last_player_count: 0,
            last_npc_count: 0,
            arrow_left: false,
            arrow_right: false,
            arrow_up: false,
            arrow_down: false,
            cursor_x: 0,
            cursor_y: 0,
        }));

        let render_state = state.clone();
        platform::install_drag_timer(
            &window,
            Rc::new(RefCell::new(move || render_state.borrow_mut().render())),
        );

        self.next_frame = Instant::now();
        self.window = Some(window);
        self.state = Some(state);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_x = position.x as i32;
                self.cursor_y = position.y as i32;
                if let Some(state) = &self.state {
                    let mut state = state.borrow_mut();
                    state.cursor_x = self.cursor_x;
                    state.cursor_y = self.cursor_y;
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
                    if let (Some(game_screen), Some(session)) =
                        (&mut state.game_screen, &state.session)
                    {
                        game_screen.handle_click(self.cursor_x, self.cursor_y, session);
                    } else if let Some(title_screen) = &mut state.title_screen {
                        title_screen.handle_click(self.cursor_x, self.cursor_y);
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
                    }
                }
                if pressed {
                    if let Some(character) =
                        key_to_character(&event.logical_key, event.text.as_deref())
                    {
                        if let Some(state) = &self.state {
                            let mut state = state.borrow_mut();
                            state.idle_ticks = 0;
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
        // boot.step() only does one stage of work per call, so while it's running there's no
        // reason to wait out the normal UI frame interval between calls - drive it as fast as
        // the stages themselves run, then drop back to paced redraws once it's done.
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
        Key::Named(NamedKey::Tab) => Some(9),
        Key::Named(NamedKey::Enter) => Some(10),
        Key::Named(NamedKey::Space) => Some(32),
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

    // On Windows, dragging/resizing a window enters a modal loop inside DefWindowProc that
    // blocks winit's normal event loop (and even its with_msg_hook, which only sees messages
    // pumped by winit's own outer loop) until the drag ends. A WM_TIMER still reaches the
    // window procedure inside that modal loop, so we subclass the window to render directly
    // from WM_TIMER, forwarding everything else to winit's original procedure.
    //
    // The timer itself is only armed between WM_ENTERSIZEMOVE and WM_EXITSIZEMOVE (i.e. only
    // for the duration of an actual drag/resize) - it used to be armed unconditionally for the
    // window's entire lifetime, which left it running in parallel with winit's own ~20ms
    // FRAME_INTERVAL pacing during ordinary (non-dragging) play. Both timers independently
    // triggered `render()` (and so `GameScreen::tick()`), driving the game-logic rate at close
    // to double the intended ~50Hz - the cause of animations/ticks running too fast.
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
