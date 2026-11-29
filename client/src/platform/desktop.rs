// The desktop half of the platform layer: the things here are the standard library's, and are
// only wrapped at all so the web half has something to stand opposite.
pub use std::time::Instant;

// Drives a future to completion on the calling thread. The browser cannot do this at all, which
// is why the gpu setup it shares with the desktop is written as a future in the first place.
pub fn block_on<F: std::future::Future>(future: F) -> F::Output {
    pollster::block_on(future)
}

// Reads one of the cache's files. On the desktop that is what it sounds like.
pub fn read_cache_file(cache_dir: &std::path::Path, name: &str) -> Option<Vec<u8>> {
    std::fs::read(cache_dir.join(name)).ok()
}

// Where a line of output goes. The browser has no stdout attached to anything a user can see.
pub fn log(message: &str) {
    println!("{message}");
}

// Windows blocks winit's event loop while a window is being dragged or resized, so the client
// has to be driven from a timer that still fires inside that loop. Every other desktop platform
// keeps delivering events as normal and takes the no-op below.
pub use drag_timer::install_drag_timer;

#[cfg(windows)]
mod drag_timer {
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
mod drag_timer {
    use std::cell::RefCell;
    use std::rc::Rc;

    use winit::window::Window;

    pub fn install_drag_timer(_window: &Window, _redraw: Rc<RefCell<dyn FnMut()>>) {}
}

// Scoped threads, straight from the standard library. The web half has to stand in for these.
pub use std::thread::scope;

mod desktop_net;
pub use desktop_net::{Socket, sleep};

// Runs the login handshake. On the desktop that is a thread of its own, blocking on the socket
// the way the original client does; the browser has no thread to give it (see the web half).
pub fn spawn_login<F>(future: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    std::thread::spawn(move || block_on(future));
}

// Wall-clock time, used for seeding and for naming benchmark files.
pub use std::time::{SystemTime, UNIX_EPOCH};
