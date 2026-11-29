// Rust-only, web only: the browser has no way to open the raw TCP socket the 317 protocol is
// spoken over, so the web client talks to this instead. It is two things at once, both only
// needed because of that: a WebSocket pumped byte for byte into a TCP connection to the game
// server, and a static file server for the client itself and the cache it reads.
//
// Nothing here understands the protocol. A WebSocket message is a chunk of the byte stream and
// nothing more - the client buffers them back into one, the same way it would read a socket.
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::Router;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{RawQuery, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::get;
use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tower_http::services::ServeDir;
use tower_http::set_header::SetResponseHeaderLayer;

pub const DEFAULT_PORT: u16 = 8080;
pub const DEFAULT_GAME_HOST: &str = "127.0.0.1";
pub const DEFAULT_GAME_PORT: u16 = 43594;

pub struct Bridge {
    pub game_host: String,
    pub game_port: u16,
    // How far above the game port the bridge will still connect. One, for the on-demand stream.
    // Anything further is refused: this is a development tool, not an open proxy.
    pub extra_ports: u16,
}

impl Bridge {
    pub fn new(game_host: String, game_port: u16) -> Arc<Self> {
        Arc::new(Bridge {
            game_host,
            game_port,
            extra_ports: 1,
        })
    }

    fn port_for(&self, offset: u16) -> Option<u16> {
        (offset <= self.extra_ports).then(|| self.game_port + offset)
    }
}

pub fn router(bridge: Arc<Bridge>) -> Router {
    router_with_directories(bridge, PathBuf::from("web"), PathBuf::from("client/cache"))
}

pub fn router_with_directories(
    bridge: Arc<Bridge>,
    web_dir: impl AsRef<Path>,
    cache_dir: impl AsRef<Path>,
) -> Router {
    Router::new()
        .route("/ws", get(websocket))
        .nest_service("/cache", ServeDir::new(cache_dir.as_ref()))
        .fallback_service(ServeDir::new(web_dir.as_ref()).append_index_html_on_directories(true))
        // Shared memory - which is how wasm gets threads - is only handed to a page the browser
        // has isolated from everything else.
        .layer(SetResponseHeaderLayer::overriding(
            header::HeaderName::from_static("cross-origin-opener-policy"),
            HeaderValue::from_static("same-origin"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::HeaderName::from_static("cross-origin-embedder-policy"),
            HeaderValue::from_static("require-corp"),
        ))
        .with_state(bridge)
}

// `?offset=1`, which is how the on-demand fetcher asks for its second connection: one above the
// game port, whatever that happens to be. An offset rather than a port so the browser needs to
// know nothing about how the server end is numbered. One field isn't worth an extractor, so it
// comes off the raw query string.
fn requested_offset(query: Option<&str>) -> u16 {
    query
        .unwrap_or("")
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(key, _)| *key == "offset")
        .and_then(|(_, value)| value.parse().ok())
        .unwrap_or(0)
}

async fn websocket(
    upgrade: WebSocketUpgrade,
    State(bridge): State<Arc<Bridge>>,
    RawQuery(query): RawQuery,
) -> impl IntoResponse {
    let offset = requested_offset(query.as_deref());
    let Some(port) = bridge.port_for(offset) else {
        return (
            StatusCode::FORBIDDEN,
            format!("the bridge carries no port {offset} above the game port"),
        )
            .into_response();
    };
    upgrade.on_upgrade(move |socket| proxy(socket, bridge, port))
}

async fn proxy(socket: WebSocket, bridge: Arc<Bridge>, port: u16) {
    let stream = match TcpStream::connect((bridge.game_host.as_str(), port)).await {
        Ok(stream) => stream,
        Err(error) => {
            eprintln!("[bridge] could not reach {}:{port}: {error}", bridge.game_host);
            return;
        }
    };
    // The protocol writes small packets and waits on the answer, so Nagle would hold them back.
    let _ = stream.set_nodelay(true);
    let (mut from_game, mut to_game) = stream.into_split();
    let (mut to_browser, mut from_browser) = socket.split();

    let browser_to_game = async move {
        while let Some(Ok(message)) = from_browser.next().await {
            match message {
                Message::Binary(bytes) => {
                    if to_game.write_all(&bytes).await.is_err() {
                        break;
                    }
                }
                Message::Close(_) => break,
                // Text, ping and pong carry nothing the protocol knows about.
                _ => {}
            }
        }
    };

    let game_to_browser = async move {
        let mut buffer = vec![0u8; 8192];
        loop {
            match from_game.read(&mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(read) => {
                    let chunk = Message::Binary(buffer[..read].to_vec().into());
                    if to_browser.send(chunk).await.is_err() {
                        break;
                    }
                }
            }
        }
    };

    // Either end hanging up ends the other: a half-open proxy helps nobody.
    tokio::select! {
        _ = browser_to_game => {}
        _ = game_to_browser => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_game_port_and_the_on_demand_one_above_it_are_carried() {
        let bridge = Bridge::new("127.0.0.1".to_string(), 43594);
        assert_eq!(bridge.port_for(0), Some(43594), "the game port itself");
        assert_eq!(bridge.port_for(1), Some(43595), "the on-demand stream");
        assert_eq!(bridge.port_for(2), None);
        assert_eq!(bridge.port_for(1000), None);
    }

    #[test]
    fn the_offset_comes_off_the_query_string() {
        assert_eq!(requested_offset(Some("offset=1")), 1);
        assert_eq!(requested_offset(Some("x=1&offset=1&y=2")), 1);
        assert_eq!(requested_offset(Some("")), 0, "no offset is the game port");
        assert_eq!(requested_offset(None), 0);
        assert_eq!(requested_offset(Some("offset=not-a-number")), 0);
    }
}
