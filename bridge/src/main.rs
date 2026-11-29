use std::net::SocketAddr;
use std::path::PathBuf;

use bridge::{Bridge, DEFAULT_GAME_HOST, DEFAULT_GAME_PORT, DEFAULT_PORT, router_with_directories};

#[tokio::main]
async fn main() {
    let mut port = DEFAULT_PORT;
    let mut game_host = DEFAULT_GAME_HOST.to_string();
    let mut game_port = DEFAULT_GAME_PORT;
    let mut web_dir = PathBuf::from("web");
    let mut cache_dir = PathBuf::from("client/cache");

    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut index = 0;
    while index < args.len() {
        let value = args.get(index + 1).cloned();
        match args[index].as_str() {
            "--port" => port = value.and_then(|v| v.parse().ok()).unwrap_or(port),
            "--game-host" => game_host = value.unwrap_or(game_host),
            "--game-port" => game_port = value.and_then(|v| v.parse().ok()).unwrap_or(game_port),
            "--web-dir" => web_dir = value.map(PathBuf::from).unwrap_or(web_dir),
            "--cache-dir" => cache_dir = value.map(PathBuf::from).unwrap_or(cache_dir),
            other => {
                eprintln!("[bridge] unknown argument {other}");
                eprintln!(
                    "[bridge] usage: bridge [--port N] [--game-host HOST] [--game-port N] [--web-dir DIR] [--cache-dir DIR]"
                );
                return;
            }
        }
        index += 2;
    }

    let bridge = Bridge::new(game_host, game_port);
    let (host, game) = (bridge.game_host.clone(), bridge.game_port);
    let app = router_with_directories(bridge, &web_dir, &cache_dir);

    let address = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = match tokio::net::TcpListener::bind(address).await {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("[bridge] could not listen on {address}: {error}");
            return;
        }
    };
    println!("[bridge] client at http://localhost:{port} from {}", web_dir.display());
    println!("[bridge] cache from {}", cache_dir.display());
    println!("[bridge] ws://localhost:{port}/ws -> {host}:{game}");
    if let Err(error) = axum::serve(listener, app).await {
        eprintln!("[bridge] stopped: {error}");
    }
}
