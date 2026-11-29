// The web socket, in both senses. A browser cannot open the TCP connection the 317 protocol is
// spoken over, so the client talks to the bridge over a WebSocket and the bridge carries the
// bytes the rest of the way (see bridge/).
//
// The WebSocket's own reads are events rather than calls, so what arrives is buffered here and
// handed out the way a socket would hand it out. Nothing waits: a read that cannot be answered
// yet parks its waker, and the message event wakes it.
use std::cell::RefCell;
use std::collections::VecDeque;
use std::future::Future;
use std::io::{Error, ErrorKind};
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::prelude::wasm_bindgen;

#[derive(PartialEq, Eq, Clone, Copy)]
enum State {
    Connecting,
    Open,
    Closed,
}

struct Shared {
    incoming: VecDeque<u8>,
    state: State,
    waker: Option<Waker>,
}

impl Shared {
    fn wake(&mut self) {
        if let Some(waker) = self.waker.take() {
            waker.wake();
        }
    }
}

pub struct Socket {
    socket: web_sys::WebSocket,
    shared: Rc<RefCell<Shared>>,
    // Dropping a closure unregisters it, so the handlers are held for as long as the socket is.
    _handlers: Rc<Handlers>,
}

struct Handlers {
    _message: Closure<dyn FnMut(web_sys::MessageEvent)>,
    _open: Closure<dyn FnMut()>,
    _close: Closure<dyn FnMut()>,
    _error: Closure<dyn FnMut()>,
}

// The bridge is served from the same origin as the page, so the client never has to be told
// where it is. `offset` picks which of the ports the bridge carries: 0 for the game, 1 for the
// on-demand stream, which is all the browser needs to know about the numbering at the far end.
fn bridge_url(offset: u16) -> Option<String> {
    let location = web_sys::window()?.location();
    let scheme = if location.protocol().ok()? == "https:" {
        "wss"
    } else {
        "ws"
    };
    let host = location.host().ok()?;
    Some(if offset == 0 {
        format!("{scheme}://{host}/ws")
    } else {
        format!("{scheme}://{host}/ws?offset={offset}")
    })
}

impl Socket {
    // `host` is the server the bridge connects onward to, which it was told at startup, so only
    // the port matters here - and only as the offset the bridge knows it by.
    pub async fn connect(_host: &str, port: u16) -> std::io::Result<Self> {
        let offset = port.saturating_sub(crate::LOGIN_PORT);
        let url = bridge_url(offset)
            .ok_or_else(|| Error::new(ErrorKind::Other, "no page to take the bridge's address from"))?;
        let socket = web_sys::WebSocket::new(&url)
            .map_err(|_| Error::new(ErrorKind::ConnectionRefused, "the bridge refused the socket"))?;
        socket.set_binary_type(web_sys::BinaryType::Arraybuffer);

        let shared = Rc::new(RefCell::new(Shared {
            incoming: VecDeque::new(),
            state: State::Connecting,
            waker: None,
        }));

        let message = {
            let shared = shared.clone();
            Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |event: web_sys::MessageEvent| {
                let Ok(buffer) = event.data().dyn_into::<js_sys::ArrayBuffer>() else {
                    return;
                };
                let bytes = js_sys::Uint8Array::new(&buffer).to_vec();
                let mut shared = shared.borrow_mut();
                shared.incoming.extend(bytes);
                shared.wake();
            })
        };
        let open = {
            let shared = shared.clone();
            Closure::<dyn FnMut()>::new(move || {
                let mut shared = shared.borrow_mut();
                shared.state = State::Open;
                shared.wake();
            })
        };
        let close = {
            let shared = shared.clone();
            Closure::<dyn FnMut()>::new(move || {
                let mut shared = shared.borrow_mut();
                shared.state = State::Closed;
                shared.wake();
            })
        };
        let error = {
            let shared = shared.clone();
            Closure::<dyn FnMut()>::new(move || {
                let mut shared = shared.borrow_mut();
                shared.state = State::Closed;
                shared.wake();
            })
        };
        socket.set_onmessage(Some(message.as_ref().unchecked_ref()));
        socket.set_onopen(Some(open.as_ref().unchecked_ref()));
        socket.set_onclose(Some(close.as_ref().unchecked_ref()));
        socket.set_onerror(Some(error.as_ref().unchecked_ref()));

        let handlers = Rc::new(Handlers {
            _message: message,
            _open: open,
            _close: close,
            _error: error,
        });

        Connected {
            shared: shared.clone(),
        }
        .await?;

        Ok(Socket {
            socket,
            shared,
            _handlers: handlers,
        })
    }

    pub async fn read_exact(&mut self, buffer: &mut [u8]) -> std::io::Result<()> {
        ReadExact {
            shared: self.shared.clone(),
            buffer,
        }
        .await
    }

    // What has arrived so far, and nothing if nothing has. This is how the packet reader is
    // driven in the browser: once per frame, taking whatever is there.
    pub fn read_available(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let mut shared = self.shared.borrow_mut();
        if shared.incoming.is_empty() && shared.state == State::Closed {
            return Err(Error::new(ErrorKind::ConnectionAborted, "the bridge hung up"));
        }
        let taken = shared.incoming.len().min(buffer.len());
        for slot in buffer.iter_mut().take(taken) {
            *slot = shared.incoming.pop_front().unwrap_or(0);
        }
        Ok(taken)
    }

    pub fn write_all(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        self.socket
            .send_with_u8_array(bytes)
            .map_err(|_| Error::new(ErrorKind::BrokenPipe, "the bridge would not take the write"))
    }

    // Both halves share the one WebSocket, which has no read and write end to separate.
    pub fn try_clone(&self) -> std::io::Result<Self> {
        Ok(Socket {
            socket: self.socket.clone(),
            shared: self.shared.clone(),
            _handlers: self._handlers.clone(),
        })
    }

    pub fn is_open(&self) -> bool {
        self.shared.borrow().state != State::Closed
    }
}

struct Connected {
    shared: Rc<RefCell<Shared>>,
}

impl Future for Connected {
    type Output = std::io::Result<()>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let mut shared = self.shared.borrow_mut();
        match shared.state {
            State::Open => Poll::Ready(Ok(())),
            State::Closed => Poll::Ready(Err(Error::new(
                ErrorKind::ConnectionRefused,
                "the bridge is not there",
            ))),
            State::Connecting => {
                shared.waker = Some(context.waker().clone());
                Poll::Pending
            }
        }
    }
}

struct ReadExact<'a> {
    shared: Rc<RefCell<Shared>>,
    buffer: &'a mut [u8],
}

impl Future for ReadExact<'_> {
    type Output = std::io::Result<()>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        let mut shared = this.shared.borrow_mut();
        if shared.incoming.len() >= this.buffer.len() {
            for slot in this.buffer.iter_mut() {
                *slot = shared.incoming.pop_front().unwrap_or(0);
            }
            return Poll::Ready(Ok(()));
        }
        if shared.state == State::Closed {
            return Poll::Ready(Err(Error::new(
                ErrorKind::UnexpectedEof,
                "the bridge hung up mid-read",
            )));
        }
        shared.waker = Some(context.waker().clone());
        Poll::Pending
    }
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = setTimeout)]
    fn set_timeout(callback: &js_sys::Function, milliseconds: i32) -> i32;
}

// The browser's one thread cannot be slept, so waiting is a timer and a future.
pub async fn sleep(duration: Duration) {
    let promise = js_sys::Promise::new(&mut |resolve, _reject| {
        set_timeout(&resolve, duration.as_millis() as i32);
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}
