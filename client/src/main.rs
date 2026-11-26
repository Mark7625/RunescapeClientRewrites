mod audio;
mod bench;
mod boot;
mod cache;
mod censor;
mod definition;
mod gfx;
mod ondemand;
mod rand_util;
mod rasterizer;
mod rs_interface;
mod scene;
mod screen;
mod util;

use boot::{BootSequence, GameAssets, StepOutcome};

use std::cell::RefCell;
use std::num::NonZeroU32;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use softbuffer::{Context, Surface};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Icon, Window, WindowId};

use gfx::DrawingArea;
use screen::TitleScreen;

const WIDTH: i32 = 765;
const HEIGHT: i32 = 503;

// Matches RSApplet's default delayTime of 20ms (50 ticks/sec).
const FRAME_INTERVAL: Duration = Duration::from_millis(20);

struct RenderState {
    surface: Surface<Rc<Window>, Rc<Window>>,
    drawing_area: DrawingArea,
    boot: Option<BootSequence>,
    title_screen: Option<TitleScreen>,
    game_assets: Option<GameAssets>,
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
            if let Some(title_screen) = &mut self.title_screen {
                title_screen.tick += 1;
                self.drawing_area.clear();
                title_screen.draw(&mut self.drawing_area);
            }
        }

        self.surface.resize(NonZeroU32::new(WIDTH as u32).unwrap(), NonZeroU32::new(HEIGHT as u32).unwrap()).unwrap();
        let mut buffer = self.surface.buffer_mut().unwrap();
        for (dst, src) in buffer.iter_mut().zip(self.drawing_area.pixels.iter()) {
            *dst = *src as u32;
        }
        buffer.present().unwrap();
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
        App { window: None, state: None, cursor_x: 0, cursor_y: 0, next_frame: Instant::now() }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let attributes = Window::default_attributes()
            .with_title("Jagex")
            .with_inner_size(winit::dpi::LogicalSize::new(WIDTH as f64, HEIGHT as f64))
            .with_resizable(false)
            .with_window_icon(load_icon());
        let window = Rc::new(event_loop.create_window(attributes).unwrap());

        let context = Context::new(window.clone()).unwrap();
        let surface = Surface::new(&context, window.clone()).unwrap();
        let boot = BootSequence::new(Path::new("cache"));

        let state = Rc::new(RefCell::new(RenderState {
            surface,
            drawing_area: DrawingArea::new(WIDTH, HEIGHT),
            boot: Some(boot),
            title_screen: None,
            game_assets: None,
        }));

        let render_state = state.clone();
        platform::install_drag_timer(&window, Rc::new(RefCell::new(move || render_state.borrow_mut().render())));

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
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                if let Some(state) = &self.state {
                    if let Some(title_screen) = &mut state.borrow_mut().title_screen {
                        title_screen.handle_click(self.cursor_x, self.cursor_y);
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                if let Some(character) = key_to_character(&event.logical_key, event.text.as_deref()) {
                    if let Some(state) = &self.state {
                        if let Some(title_screen) = &mut state.borrow_mut().title_screen {
                            title_screen.handle_character(character);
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
        let booting = self.state.as_ref().is_some_and(|state| state.borrow().boot.is_some());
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
        CallWindowProcW, GetWindowLongPtrW, SetTimer, SetWindowLongPtrW, GWLP_WNDPROC, WM_TIMER,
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
    pub fn install_drag_timer(window: &Window, redraw: Rc<RefCell<dyn FnMut()>>) {
        let Ok(handle) = window.window_handle() else { return };
        let RawWindowHandle::Win32(handle) = handle.as_raw() else { return };
        let hwnd = handle.hwnd.get() as HWND;

        REDRAW.with(|r| *r.borrow_mut() = Some(redraw));

        unsafe {
            let original = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
            ORIGINAL_WNDPROC.with(|o| o.set(original));
            SetWindowLongPtrW(hwnd, GWLP_WNDPROC, subclass_proc as *const () as isize);
            SetTimer(hwnd, DRAG_TIMER_ID, 20, None);
        }
    }

    unsafe extern "system" fn subclass_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if msg == WM_TIMER && wparam == DRAG_TIMER_ID {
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
