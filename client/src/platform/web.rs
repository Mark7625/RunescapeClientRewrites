// The web half of the platform layer. Everything here exists because the browser offers no
// equivalent of what the desktop takes from the operating system.
use std::cell::RefCell;
use std::collections::HashMap;

// std::time::Instant has no clock to read under wasm32-unknown-unknown and panics on use;
// web-time reads the page's performance clock and is otherwise the same type.
pub use web_time::Instant;

// Nothing may block the browser's one thread, so this exists only to be refused. The web build
// drives its futures with wasm_bindgen_futures::spawn_local instead.
pub fn block_on<F: std::future::Future>(_future: F) -> F::Output {
    panic!("the browser's main thread cannot be blocked - drive this with spawn_local instead")
}

thread_local! {
    // The cache, fetched over HTTP into memory before the client starts. 13 MB of it, which is
    // small enough that holding the whole thing beats teaching the client to read it in pieces.
    static CACHE: RefCell<HashMap<String, Vec<u8>>> = RefCell::new(HashMap::new());
}

pub fn store_cache_file(name: &str, bytes: Vec<u8>) {
    CACHE.with(|cache| cache.borrow_mut().insert(name.to_string(), bytes));
}

pub fn read_cache_file(_cache_dir: &std::path::Path, name: &str) -> Option<Vec<u8>> {
    CACHE.with(|cache| cache.borrow().get(name).cloned())
}

pub fn log(message: &str) {
    web_sys::console::log_1(&message.into());
}

// Only Windows stops delivering events mid-drag, so there is nothing for the browser to work
// around; the signature is kept so the caller doesn't have to know that.
pub fn install_drag_timer(
    _window: &winit::window::Window,
    _redraw: std::rc::Rc<RefCell<dyn FnMut()>>,
) {
}

// A stand-in for std::thread::scope with the same shape and none of the threads: `spawn` runs
// the closure there and then, and the handle it hands back is holding the answer already. Wasm
// can be built with threads, but only with shared memory and the page isolation that demands,
// and the loading it covers is a few hundred milliseconds of work done once.
pub struct Scope<'scope, 'env: 'scope> {
    marker: std::marker::PhantomData<(&'scope (), &'env ())>,
}

pub struct ScopedJoinHandle<T>(T);

impl<T> ScopedJoinHandle<T> {
    pub fn join(self) -> Result<T, Box<dyn std::any::Any + Send + 'static>> {
        Ok(self.0)
    }
}

impl<'scope, 'env> Scope<'scope, 'env> {
    pub fn spawn<F, T>(&'scope self, f: F) -> ScopedJoinHandle<T>
    where
        F: FnOnce() -> T + Send + 'scope,
        T: Send + 'scope,
    {
        ScopedJoinHandle(f())
    }
}

pub fn scope<'env, F, T>(f: F) -> T
where
    F: for<'scope> FnOnce(&'scope Scope<'scope, 'env>) -> T,
{
    f(&Scope {
        marker: std::marker::PhantomData,
    })
}

mod web_net;
pub use web_net::{Socket, sleep};

// The browser's answer to a thread: the handshake runs as a task on the one thread there is,
// parked on the socket's futures between messages rather than blocking.
pub fn spawn_login<F>(future: F)
where
    F: std::future::Future<Output = ()> + 'static,
{
    wasm_bindgen_futures::spawn_local(future);
}

mod web_boot;
pub use web_boot::{fetch_cache, page_canvas, replace_canvas, set_status, webgpu_available};

// Wall-clock time, read from the page rather than from a system call that isn't there.
pub use web_time::{SystemTime, UNIX_EPOCH};
