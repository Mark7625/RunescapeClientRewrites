// Drives the bridge the way the web client will: a WebSocket in one end, a TCP socket out the
// other, with a stand-in for the game server on the far side.
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::Message;

// Stands in for the game server: reads one request, answers with one reply, hangs up.
async fn fake_game_server(expected: &'static [u8], reply: &'static [u8]) -> (u16, tokio::task::JoinHandle<Vec<u8>>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut received = vec![0u8; expected.len()];
        stream.read_exact(&mut received).await.unwrap();
        stream.write_all(reply).await.unwrap();
        stream.flush().await.unwrap();
        received
    });
    (port, handle)
}

async fn start_bridge(game_port: u16) -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let game_port = game_port.to_string();
    tokio::spawn(async move {
        let app = bridge::router(bridge::Bridge::new(
            "127.0.0.1".to_string(),
            game_port.parse().unwrap(),
        ));
        axum::serve(listener, app).await.unwrap();
    });
    // Give the server a moment to start accepting.
    tokio::time::sleep(Duration::from_millis(50)).await;
    port
}

#[tokio::test]
async fn bytes_cross_the_bridge_in_both_directions() {
    let request = b"\x0e\x05 a login handshake".as_slice();
    let reply = b"\x00 and whatever comes back".as_slice();
    let (game_port, game) = fake_game_server(request, reply).await;
    let bridge_port = start_bridge(game_port).await;

    let (mut socket, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{bridge_port}/ws"))
        .await
        .expect("the bridge refused the websocket");

    // Deliberately split across two messages: a websocket message is a chunk of the byte stream,
    // not a protocol packet, and the bridge must not care where the boundaries fall.
    socket
        .send(Message::Binary(request[..4].to_vec().into()))
        .await
        .unwrap();
    socket
        .send(Message::Binary(request[4..].to_vec().into()))
        .await
        .unwrap();

    let received = tokio::time::timeout(Duration::from_secs(5), game)
        .await
        .expect("the game server never saw the request")
        .unwrap();
    assert_eq!(received, request, "the bytes arrived altered");

    let mut returned = Vec::new();
    while returned.len() < reply.len() {
        let message = tokio::time::timeout(Duration::from_secs(5), socket.next())
            .await
            .expect("the reply never came back")
            .unwrap()
            .unwrap();
        match message {
            Message::Binary(bytes) => returned.extend_from_slice(&bytes),
            Message::Close(_) => break,
            _ => {}
        }
    }
    assert_eq!(returned, reply, "the reply arrived altered");
}

#[tokio::test]
async fn an_offset_the_bridge_does_not_carry_is_refused() {
    let bridge_port = start_bridge(50000).await;
    // One above the game port is the on-demand stream, which is carried; 7 is not.
    let refused = tokio_tungstenite::connect_async(format!(
        "ws://127.0.0.1:{bridge_port}/ws?offset=7"
    ))
    .await;
    assert!(
        refused.is_err(),
        "the bridge is a development tool, not an open proxy"
    );
}

#[tokio::test]
async fn the_cache_and_the_page_are_served_over_http() {
    let directory = std::env::temp_dir().join("bridge_http_test");
    std::fs::create_dir_all(directory.join("web")).unwrap();
    std::fs::create_dir_all(directory.join("cache")).unwrap();
    std::fs::write(directory.join("web/index.html"), "<!doctype html>hello").unwrap();
    std::fs::write(directory.join("cache/main_file_cache.idx0"), [1u8, 2, 3]).unwrap();

    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let app = bridge::router_with_directories(
        bridge::Bridge::new("127.0.0.1".to_string(), 50000),
        directory.join("web"),
        directory.join("cache"),
    );
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    tokio::time::sleep(Duration::from_millis(50)).await;

    assert_eq!(get(port, "/").await, b"<!doctype html>hello".to_vec());
    assert_eq!(get(port, "/cache/main_file_cache.idx0").await, vec![1, 2, 3]);
}

// A bare HTTP/1.1 GET, so the test doesn't need a client library for three requests.
async fn get(port: u16, path: &str) -> Vec<u8> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    stream
        .write_all(format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").as_bytes())
        .await
        .unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await.unwrap();
    let split = response
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .expect("no end of headers");
    response[split + 4..].to_vec()
}
