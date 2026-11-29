use std::time::Duration;

use crate::platform::Socket;

use super::isaac::IsaacRng;
use super::out_buffer::OutBuffer;
use super::session::Session;
use super::text_class::name_to_long;

pub enum LoginOutcome {
    Success(Session),
    Failed { message1: String, message2: String },
}

fn failed(message1: &str, message2: &str) -> LoginOutcome {
    LoginOutcome::Failed {
        message1: message1.to_string(),
        message2: message2.to_string(),
    }
}

fn response_message(code: i32) -> Option<LoginOutcome> {
    match code {
        3 => Some(failed("", "Invalid username or password.")),
        4 => Some(failed(
            "Your account has been disabled.",
            "Please check your message-center for details.",
        )),
        5 => Some(failed(
            "Your account is already logged in.",
            "Try again in 60 secs...",
        )),
        6 => Some(failed(
            "RuneScape has been updated!",
            "Please reload this page.",
        )),
        7 => Some(failed(
            "This world is full.",
            "Please use a different world.",
        )),
        8 => Some(failed("Unable to connect.", "Login server offline.")),
        9 => Some(failed(
            "Login limit exceeded.",
            "Too many connections from your address.",
        )),
        10 => Some(failed("Unable to connect.", "Bad session id.")),
        11 => Some(failed("", "Login server rejected session.")),
        12 => Some(failed(
            "You need a members account to login to this world.",
            "Please subscribe, or use a different world.",
        )),
        13 => Some(failed(
            "Could not complete login.",
            "Please try using a different world.",
        )),
        14 => Some(failed(
            "The server is being updated.",
            "Please wait 1 minute and try again.",
        )),
        16 => Some(failed(
            "Login attempts exceeded.",
            "Please wait 1 minute and try again.",
        )),
        17 => Some(failed(
            "You are standing in a members-only area.",
            "To play on this world move to a free area first",
        )),
        20 => Some(failed(
            "Invalid loginserver requested",
            "Please try using a different world.",
        )),
        _ => None,
    }
}

// `reconnect` matches Java's Client.login(..., recoveredConnection) - only changes the login
// block's leading opcode byte (18 instead of 16); this port always passes false today.
#[allow(clippy::too_many_arguments)]
pub async fn login_with_mode(
    host: &str,
    port: u16,
    username: &str,
    password: &str,
    reconnect: bool,
    low_memory: bool,
    censor_data: crate::censor::CensorData,
    animation_sequences: Vec<crate::definition::AnimationSequence>,
    uid: i32,
    item_definition_index: crate::definition::ItemDefinitionIndex,
    rs_interfaces: Vec<crate::rs_interface::RSInterface>,
) -> LoginOutcome {
    match login_inner(
        host,
        port,
        username,
        password,
        reconnect,
        low_memory,
        censor_data,
        animation_sequences,
        uid,
        item_definition_index,
        rs_interfaces,
    )
    .await
    {
        Ok(outcome) => outcome,
        Err(_) => failed("", "Error connecting to server."),
    }
}

#[allow(clippy::too_many_arguments)]
async fn login_inner(
    host: &str,
    port: u16,
    username: &str,
    password: &str,
    reconnect: bool,
    low_memory: bool,
    censor_data: crate::censor::CensorData,
    animation_sequences: Vec<crate::definition::AnimationSequence>,
    uid: i32,
    item_definition_index: crate::definition::ItemDefinitionIndex,
    rs_interfaces: Vec<crate::rs_interface::RSInterface>,
) -> std::io::Result<LoginOutcome> {
    let mut initial_response_failures = 0;

    loop {
        let mut stream = Socket::connect(host, port).await?;

        let name_hash = ((name_to_long(username) >> 16) & 31) as i32;
        stream.write_all(&[14u8, name_hash as u8])?;

        let mut header = [0u8; 9];
        stream.read_exact(&mut header).await?;
        let initial_response_code = header[8] as i32;

        let mut response_code = initial_response_code;
        if response_code == 0 {
            let mut session_key_bytes = [0u8; 8];
            stream.read_exact(&mut session_key_bytes).await?;
            let server_session_key = i64::from_be_bytes(session_key_bytes);

            let seed = [
                rand_i32(),
                rand_i32(),
                (server_session_key >> 32) as i32,
                server_session_key as i32,
            ];

            let mut inner = OutBuffer::new();
            inner.put(10);
            for s in seed {
                inner.put_int(s);
            }
            inner.put_int(uid);
            inner.put_string(username);
            inner.put_string(password);
            inner.generate_keys();

            let mut login_packet = OutBuffer::new();
            login_packet.put(if reconnect { 18 } else { 16 });
            login_packet.put(inner.position as i32 + 40);
            login_packet.put(255);
            login_packet.put_short(317);
            login_packet.put(low_memory as i32);
            for _ in 0..9 {
                login_packet.put_int(0); // cache CRCs - unused by the reference test server
            }
            login_packet.put_bytes(&inner.buffer, inner.position, 0);

            let encryptor = IsaacRng::new(&seed);
            let mut decryptor_seed = seed;
            for s in decryptor_seed.iter_mut() {
                *s = s.wrapping_add(50);
            }
            let decryptor = IsaacRng::new(&decryptor_seed);

            stream.write_all(&login_packet.buffer[0..login_packet.position])?;

            let mut code_byte = [0u8; 1];
            stream.read_exact(&mut code_byte).await?;
            response_code = code_byte[0] as i32;

            if response_code == 1 {
                crate::platform::sleep(Duration::from_secs(2)).await;
                continue;
            }
            if response_code == 2 || response_code == 15 {
                let mut rest = [0u8; 2];
                stream.read_exact(&mut rest).await?;
                let rights = rest[0] as i32;
                let flagged = rest[1] == 1;
                return Ok(LoginOutcome::Success(Session::new(
                    stream,
                    encryptor,
                    decryptor,
                    rights,
                    flagged,
                    censor_data.clone(),
                    animation_sequences,
                    item_definition_index,
                    rs_interfaces,
                )));
            }
            if response_code == 21 {
                let mut count_byte = [0u8; 1];
                stream.read_exact(&mut count_byte).await?;
                crate::platform::sleep(Duration::from_secs(count_byte[0] as u64)).await;
                continue;
            }
        }

        if response_code == -1 {
            if initial_response_code == 0 && initial_response_failures < 2 {
                initial_response_failures += 1;
                crate::platform::sleep(Duration::from_secs(2)).await;
                continue;
            }
            return Ok(if initial_response_code == 0 {
                failed(
                    "No response from loginserver",
                    "Please wait 1 minute and try again.",
                )
            } else {
                failed(
                    "No response from server",
                    "Please try using a different world.",
                )
            });
        }

        if let Some(outcome) = response_message(response_code) {
            return Ok(outcome);
        }

        return Ok(failed(
            "Unexpected server response",
            "Please try using a different world.",
        ));
    }
}

fn rand_i32() -> i32 {
    (crate::rand_util::rand_f64() * 99999999.0) as i32
}

#[cfg(test)]
mod login_integration_test {
    use super::*;

    // Ignored by default - needs a real server listening on 127.0.0.1:43594.
    #[test]
    #[ignore]
    fn connect_to_local_test_server() {
        let censor_data = crate::censor::CensorData {
            fragments: Vec::new(),
            bads: Vec::new(),
            bad_combinations: Vec::new(),
            domains: Vec::new(),
            tlds: Vec::new(),
            tld_types: Vec::new(),
        };
        match crate::platform::block_on(login_with_mode(
            "127.0.0.1",
            43594,
            "rusttestuser",
            "rusttestpass",
            false,
            false,
            censor_data,
            Vec::new(),
            0,
            crate::definition::ItemDefinitionIndex {
                stream: Vec::new(),
                stream_offsets: Vec::new(),
                item_count: 0,
                members_world: true,
            },
            Vec::new(),
        )) {
            LoginOutcome::Success(session) => {
                println!(
                    "login ok: rights={} flagged={}",
                    session.rights, session.flagged
                );
                // The server disconnects after 5s of silence - stay connected well past that
                // with only tick_keepalive() driving traffic.
                for _ in 0..400 {
                    session.tick_keepalive();
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                assert!(session.is_connected());
            }
            LoginOutcome::Failed { message1, message2 } => {
                panic!("login failed: {message1} / {message2}");
            }
        }
    }

    #[test]
    #[ignore]
    fn render_game_screen_frame() {
        use crate::boot::BootSequence;
        use crate::gfx::DrawingArea;
        use crate::screen::GameScreen;
        use std::path::Path;

        let extended_map_chunks: u32 = std::env::var("EXT_CHUNKS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        crate::config::set_active_scene(extended_map_chunks);
        // Picked up from config.txt so the dump below shows whatever the extended renderer
        // settings are currently set to.
        let gpu_settings = crate::config::ClientConfig::load(Path::new("config.txt")).gpu;
        let mut boot = BootSequence::new(
            Path::new("cache"),
            false,
            false,
            "127.0.0.1",
            false,
            crate::config::scene_size(extended_map_chunks),
        );
        loop {
            if let crate::boot::StepOutcome::Done = boot.step() {
                break;
            }
        }
        let (_title_screen, mut assets) = boot.finish();
        let censor_data = assets.censor_data.clone();
        let animation_sequences = assets.animation_sequences.clone();
        let rs_interfaces = std::mem::take(&mut assets.rs_interfaces);

        match crate::platform::block_on(login_with_mode(
            "127.0.0.1",
            43594,
            "rsscrntest",
            "rsscrntest",
            false,
            false,
            censor_data,
            animation_sequences,
            assets.uid,
            assets.item_definition_index.clone(),
            rs_interfaces,
        )) {
            LoginOutcome::Success(session) => {
                std::thread::sleep(std::time::Duration::from_millis(500));
                let mut game_screen = GameScreen::new(
                    Path::new("cache"),
                    assets,
                    "rsscrntest".to_string(),
                    false,
                    extended_map_chunks,
                    crate::config::resolve_draw_distance(extended_map_chunks, 0),
                    gpu_settings,
                );
                let mut screen = DrawingArea::new(765, 503);
                for _ in 0..30 {
                    let mut world = session.world.lock().unwrap();
                    game_screen.tick(&mut world, &session, 0, 0);
                    game_screen.draw(
                        &mut screen,
                        &mut world,
                        false,
                        false,
                        false,
                        false,
                        0,
                        0,
                        session.rights,
                        50,
                        &session,
                        false,
                        1.0,
                    );
                }
                {
                    let mut gpu_screen = DrawingArea::new(765, 503);
                    // The frames above went through the software rasterizer, which can't draw a
                    // ground-blended scene; this tells the draw below to rebuild it the way the
                    // gpu path wants it, as the real client does on a backend switch.
                    game_screen.set_gpu_renderer_active(true);
                    let mut world = session.world.lock().unwrap();
                    game_screen.draw(
                        &mut gpu_screen,
                        &mut world,
                        false,
                        false,
                        false,
                        false,
                        0,
                        0,
                        session.rights,
                        50,
                        &session,
                        true,
                        0.0,
                    );
                    drop(world);
                    let triangles = game_screen.gpu_triangles().to_vec();
                    match crate::gpu::debug_render_scene(&triangles, 512, 334, 0.8, &gpu_settings) {
                        Some(rgba) => {
                            image::save_buffer(
                                "gpu_scene_test.png",
                                &rgba,
                                512,
                                334,
                                image::ColorType::Rgba8,
                            )
                            .unwrap();
                            println!("wrote gpu_scene_test.png from {} vertices", triangles.len());
                        }
                        None => println!("no gpu adapter available, skipped gpu_scene_test.png"),
                    }
                }
                let placed = game_screen
                    .assets
                    .world_controller
                    .count_placed_renderables();
                assert!(
                    placed > 0,
                    "expected at least one placed Wall/WallDecoration/GroundDecoration/InteractiveObject to have a real Animable after a real region load"
                );
                println!("{placed} placed renderables after a real region load");
                let mut rgba = vec![0u8; (765 * 503 * 4) as usize];
                for (i, &px) in screen.pixels.iter().enumerate() {
                    rgba[i * 4] = (px >> 16) as u8;
                    rgba[i * 4 + 1] = (px >> 8) as u8;
                    rgba[i * 4 + 2] = px as u8;
                    rgba[i * 4 + 3] = 255;
                }
                image::save_buffer(
                    "game_screen_test.png",
                    &rgba,
                    765,
                    503,
                    image::ColorType::Rgba8,
                )
                .unwrap();
                println!("wrote game_screen_test.png");
            }
            LoginOutcome::Failed { message1, message2 } => {
                panic!("login failed: {message1} / {message2}");
            }
        }
    }
}
