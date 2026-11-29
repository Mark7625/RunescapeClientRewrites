use std::time::Duration;

use crate::platform::Instant;

use super::flame_colours::FlameColours;
use crate::cache::Archive;
use crate::gfx::{DrawingArea, GameFont, IndexedImage, Sprite};
use crate::rand_util::rand_f64;
use crate::rs_image_producer::RSImageProducer;

const X: i32 = 360;
const Y: i32 = 200;
const BOX_X: i32 = 202;
const BOX_Y: i32 = 171;
const FULL_WIDTH: i32 = 765;
const FULL_HEIGHT: i32 = 503;

// Java's drawFlames2 self-paces this loop independent of the render/tick rate.
const FLAME_INTERVAL: Duration = Duration::from_millis(30);

pub struct TitleScreen {
    title_sprite: Sprite,
    title_sprite_mirror: Sprite,
    logo_sprite: Sprite,
    title_box_image: IndexedImage,
    title_button_image: IndexedImage,
    font_small: GameFont,
    font_bold: GameFont,

    title_flame_rune_images: Vec<IndexedImage>,
    flame_colours: FlameColours,
    flame_left_base: Vec<i32>,
    flame_right_base: Vec<i32>,
    flame_left_buffer: Vec<i32>,
    flame_right_buffer: Vec<i32>,
    title_flames: Vec<i32>,
    title_flames_temp: Vec<i32>,
    flame_strengths: Vec<i32>,
    an_int_array_829: Vec<i32>,
    an_int_array_969: Vec<i32>,
    flame_shape_index: i32,
    last_flame_update: Instant,

    pub login_screen_state: i32,
    pub login_screen_focus: i32,
    pub entered_username: String,
    pub entered_password: String,
    pub status_string: String,
    pub login_message_1: String,
    pub login_message_2: String,
    pub tick: i32,
    pub pending_login: Option<(String, String)>,

    // Java only re-blits these when welcome_screen_raised fires; this port redraws unconditionally.
    top_centre_background_tile: RSImageProducer,
    bottom_centre_background_tile: RSImageProducer,
    login_box_left_background_tile: RSImageProducer,
    bottom_left_background_tile: RSImageProducer,
    bottom_right_background_tile: RSImageProducer,
    middle_left_background_tile: RSImageProducer,
    middle_right_background_tile: RSImageProducer,
    pub welcome_screen_raised: bool,
}

impl TitleScreen {
    pub fn new(archive: &Archive, font_small: GameFont, font_bold: GameFont) -> Self {
        // Loaded in parallel since these are independent of each other and of shared state.
        let (
            title_sprite,
            title_sprite_mirror,
            logo_sprite,
            title_box_image,
            title_button_image,
            title_flame_rune_images,
            (title_flames, title_flames_temp),
        ) = crate::platform::scope(|scope| {
            let h_title = scope.spawn(|| {
                let title_data = archive.decompress_file("title.dat").unwrap();
                let title_sprite = Sprite::from_jpeg(&title_data);
                let title_sprite_mirror = title_sprite.flipped_horizontally();
                (title_sprite, title_sprite_mirror)
            });
            let h_logo = scope.spawn(|| Sprite::from_archive(archive, "logo", 0));
            let h_box = scope.spawn(|| IndexedImage::new(archive, "titlebox", 0));
            let h_button = scope.spawn(|| IndexedImage::new(archive, "titlebutton", 0));
            let h_runes = scope.spawn(|| {
                (0..12)
                    .map(|r| IndexedImage::new(archive, "runes", r))
                    .collect::<Vec<IndexedImage>>()
            });
            let h_flames = scope.spawn(initial_flame_shape);

            let (title_sprite, title_sprite_mirror) = h_title.join().unwrap();
            (
                title_sprite,
                title_sprite_mirror,
                h_logo.join().unwrap(),
                h_box.join().unwrap(),
                h_button.join().unwrap(),
                h_runes.join().unwrap(),
                h_flames.join().unwrap(),
            )
        });

        let flame_left_base = crop_sprite(&title_sprite, 0, 0, 128, 265);
        let flame_right_base = crop_sprite(&title_sprite_mirror, 255, 0, 128, 265);

        let (
            top_centre_background_tile,
            bottom_centre_background_tile,
            login_box_left_background_tile,
            bottom_left_background_tile,
            bottom_right_background_tile,
            middle_left_background_tile,
            middle_right_background_tile,
        ) = setup_background_tiles(&title_sprite, &title_sprite_mirror, &logo_sprite);

        TitleScreen {
            title_sprite,
            title_sprite_mirror,
            logo_sprite,
            title_box_image,
            title_button_image,
            font_small,
            font_bold,
            title_flame_rune_images,
            flame_colours: FlameColours::new(),
            flame_left_base,
            flame_right_base,
            flame_left_buffer: vec![0i32; 128 * 265],
            flame_right_buffer: vec![0i32; 128 * 265],
            title_flames,
            title_flames_temp,
            flame_strengths: vec![0i32; 32768],
            an_int_array_829: vec![0i32; 32768],
            an_int_array_969: vec![0i32; 256],
            flame_shape_index: 0,
            last_flame_update: Instant::now(),
            login_screen_state: 0,
            login_screen_focus: 0,
            entered_username: String::new(),
            entered_password: String::new(),
            status_string: String::new(),
            login_message_1: String::new(),
            login_message_2: "Enter your username & password.".to_string(),
            tick: 0,
            pending_login: None,
            top_centre_background_tile,
            bottom_centre_background_tile,
            login_box_left_background_tile,
            bottom_left_background_tile,
            bottom_right_background_tile,
            middle_left_background_tile,
            middle_right_background_tile,
            welcome_screen_raised: false,
        }
    }

    fn update_flame_shape(&mut self, rune_image: Option<(Vec<i8>, i32, i32, i32, i32)>) {
        let (title_flames, title_flames_temp) = initial_flame_shape();
        self.title_flames = title_flames;
        self.title_flames_temp = title_flames_temp;

        if let Some((pixels, width, height, draw_offset_x, draw_offset_y)) = rune_image {
            let mut image_pos = 0usize;
            for x in 0..height {
                for y in 0..width {
                    let pixel = pixels[image_pos];
                    image_pos += 1;
                    if pixel != 0 {
                        let _y = y + 16 + draw_offset_x;
                        let _x = x + 16 + draw_offset_y;
                        let pos = (_y + (_x << 7)) as usize;
                        self.title_flames[pos] = 0;
                    }
                }
            }
        }
    }

    fn update_flame_strength(&mut self) {
        for j in 10..117usize {
            let k = (rand_f64() * 100.0) as i32;
            if k < 50 {
                self.flame_strengths[j + (254 << 7)] = 255;
            }
        }

        for _ in 0..100 {
            let y = (rand_f64() * 124.0) as i32 + 2;
            let x = (rand_f64() * 128.0) as i32 + 128;
            let pos = (y + (x << 7)) as usize;
            self.flame_strengths[pos] = 192;
        }

        for x in 1..255usize {
            for y in 1..127usize {
                let pos = y + (x << 7);
                self.an_int_array_829[pos] = (self.flame_strengths[pos - 1]
                    + self.flame_strengths[pos + 1]
                    + self.flame_strengths[pos - 128]
                    + self.flame_strengths[pos + 128])
                    / 4;
            }
        }

        self.flame_shape_index += 128;
        if self.flame_shape_index > self.title_flames.len() as i32 {
            self.flame_shape_index -= self.title_flames.len() as i32;
            let image = (rand_f64() * 12.0) as usize;
            let rune_image = &self.title_flame_rune_images[image];
            let rune_data = (
                rune_image.pixels.clone(),
                rune_image.width,
                rune_image.height,
                rune_image.draw_offset_x,
                rune_image.draw_offset_y,
            );
            self.update_flame_shape(Some(rune_data));
        }

        for x in 1..255i32 {
            for y in 1..127i32 {
                let pos = (y + (x << 7)) as usize;
                let mask_pos = ((pos as i32 + self.flame_shape_index)
                    & (self.title_flames.len() as i32 - 1)) as usize;
                let mut i4 = self.an_int_array_829[pos + 128] - self.title_flames[mask_pos] / 5;
                if i4 < 0 {
                    i4 = 0;
                }
                self.flame_strengths[pos] = i4;
            }
        }

        self.an_int_array_969.copy_within(1..256, 0);
        let tick = self.tick as f64;
        self.an_int_array_969[255] = ((tick / 14.0).sin() * 16.0
            + (tick / 15.0).sin() * 14.0
            + (tick / 16.0).sin() * 12.0) as i32;
    }

    fn do_flames_drawing(&mut self) {
        self.flame_colours.change_colours();

        self.flame_left_buffer
            .copy_from_slice(&self.flame_left_base);

        let mut i1: i32 = 0;
        let mut pos: i32 = 1152;
        for k1 in 1..255i32 {
            let l1 = (self.an_int_array_969[k1 as usize] * (256 - k1)) / 256;
            let mut j2 = 22 + l1;
            if j2 < 0 {
                j2 = 0;
            }
            i1 += j2;
            for _l2 in j2..128 {
                let strength = self.flame_strengths[i1 as usize];
                i1 += 1;
                if strength != 0 {
                    let off = 256 - strength;
                    let colour = self.flame_colours.get_current_colour(strength);
                    let bg = self.flame_left_buffer[pos as usize];
                    self.flame_left_buffer[pos as usize] = blend(colour, bg, strength, off);
                    pos += 1;
                } else {
                    pos += 1;
                }
            }
            pos += j2;
        }

        self.flame_right_buffer
            .copy_from_slice(&self.flame_right_base);

        let mut i1: i32 = 0;
        let mut pos: i32 = 1176;
        for k2 in 1..255i32 {
            let i3 = (self.an_int_array_969[k2 as usize] * (256 - k2)) / 256;
            let k3 = 103 - i3;
            pos += i3;
            for _ in 0..k3 {
                let strength = self.flame_strengths[i1 as usize];
                i1 += 1;
                if strength != 0 {
                    let off = 256 - strength;
                    let colour = self.flame_colours.get_current_colour(strength);
                    let bg = self.flame_right_buffer[pos as usize];
                    self.flame_right_buffer[pos as usize] = blend(colour, bg, strength, off);
                    pos += 1;
                } else {
                    pos += 1;
                }
            }
            i1 += 128 - k3;
            pos += 128 - k3 - i3;
        }
    }

    fn draw_tiles(&mut self, drawing_area: &mut DrawingArea) {
        self.top_centre_background_tile
            .draw_graphics(drawing_area, 128, 0);
        self.bottom_centre_background_tile
            .draw_graphics(drawing_area, 202, 371);
        self.bottom_left_background_tile
            .draw_graphics(drawing_area, 0, 265);
        self.bottom_right_background_tile
            .draw_graphics(drawing_area, 562, 265);
        self.middle_left_background_tile
            .draw_graphics(drawing_area, 128, 171);
        self.middle_right_background_tile
            .draw_graphics(drawing_area, 562, 171);
    }

    pub fn draw(&mut self, drawing_area: &mut DrawingArea, connecting: bool) {
        self.title_sprite.draw_inverse(drawing_area, 0, 0);
        self.title_sprite_mirror.draw_inverse(
            drawing_area,
            drawing_area.width - self.title_sprite.width,
            0,
        );

        let now = Instant::now();
        if now - self.last_flame_update >= FLAME_INTERVAL {
            self.last_flame_update = now;
            self.update_flame_strength();
            self.update_flame_strength();
            self.do_flames_drawing();
        }
        self.draw_flames(drawing_area);

        self.draw_tiles(drawing_area);
        self.welcome_screen_raised = false;

        self.logo_sprite
            .draw_image(drawing_area, 382 - self.logo_sprite.width / 2, 18);
        self.title_box_image.draw(drawing_area, BOX_X, BOX_Y);

        if self.login_screen_state == 0 {
            let mut _y = BOX_Y + Y / 2 + 80;
            self.font_small.draw_centred_text_with_potential_shadow(
                drawing_area,
                &self.status_string,
                BOX_X + X / 2,
                _y,
                0x75A9A9,
                true,
            );
            _y = BOX_Y + Y / 2 - 20;
            self.font_bold.draw_centred_text_with_potential_shadow(
                drawing_area,
                "Welcome to RuneScape",
                BOX_X + X / 2,
                _y,
                0xFFFF00,
                true,
            );
            _y += 30;
            let mut _x = BOX_X + X / 2 - 80;
            let __y = BOX_Y + Y / 2 + 20;
            self.title_button_image
                .draw(drawing_area, _x - 73, __y - 20);
            self.font_bold.draw_centred_text_with_potential_shadow(
                drawing_area,
                "New User",
                _x,
                __y + 5,
                0xFFFFFF,
                true,
            );
            _x = BOX_X + X / 2 + 80;
            self.title_button_image
                .draw(drawing_area, _x - 73, __y - 20);
            self.font_bold.draw_centred_text_with_potential_shadow(
                drawing_area,
                "Existing User",
                _x,
                __y + 5,
                0xFFFFFF,
                true,
            );
        }
        if self.login_screen_state == 2 {
            let mut _y = BOX_Y + Y / 2 - 40;
            if !self.login_message_1.is_empty() {
                self.font_bold.draw_centred_text_with_potential_shadow(
                    drawing_area,
                    &self.login_message_1,
                    BOX_X + X / 2,
                    _y - 15,
                    0xFFFF00,
                    true,
                );
                self.font_bold.draw_centred_text_with_potential_shadow(
                    drawing_area,
                    &self.login_message_2,
                    BOX_X + X / 2,
                    _y,
                    0xFFFF00,
                    true,
                );
                _y += 30;
            } else {
                self.font_bold.draw_centred_text_with_potential_shadow(
                    drawing_area,
                    &self.login_message_2,
                    BOX_X + X / 2,
                    _y - 7,
                    0xFFFF00,
                    true,
                );
                _y += 30;
            }
            let username_cursor = if self.login_screen_focus == 0 && self.tick % 40 < 20 {
                "@yel@|"
            } else {
                ""
            };
            self.font_bold.draw_text_with_potential_shadow(
                drawing_area,
                &format!("Username: {}{}", self.entered_username, username_cursor),
                BOX_X + X / 2 - 90,
                _y,
                0xFFFFFF,
                true,
            );
            _y += 15;
            let password_cursor = if self.login_screen_focus == 1 && self.tick % 40 < 20 {
                "@yel@|"
            } else {
                ""
            };
            let masked_password: String = "*".repeat(self.entered_password.chars().count());
            self.font_bold.draw_text_with_potential_shadow(
                drawing_area,
                &format!("Password: {}{}", masked_password, password_cursor),
                BOX_X + X / 2 - 88,
                _y,
                0xFFFFFF,
                true,
            );
            _y += 15;
            let _ = _y;
            if !connecting {
                let mut _x = BOX_X + X / 2 - 80;
                let __y = BOX_Y + Y / 2 + 50;
                self.title_button_image
                    .draw(drawing_area, _x - 73, __y - 20);
                self.font_bold.draw_centred_text_with_potential_shadow(
                    drawing_area,
                    "Login",
                    _x,
                    __y + 5,
                    0xFFFFFF,
                    true,
                );
                _x = BOX_X + X / 2 + 80;
                self.title_button_image
                    .draw(drawing_area, _x - 73, __y - 20);
                self.font_bold.draw_centred_text_with_potential_shadow(
                    drawing_area,
                    "Cancel",
                    _x,
                    __y + 5,
                    0xFFFFFF,
                    true,
                );
            }
        }
        if self.login_screen_state == 3 {
            self.font_bold.draw_centred_text_with_potential_shadow(
                drawing_area,
                "Create a free account",
                BOX_X + X / 2,
                BOX_Y + Y / 2 - 60,
                0xFFFF00,
                true,
            );
            let mut _y = BOX_Y + Y / 2 - 35;
            self.font_bold.draw_centred_text_with_potential_shadow(
                drawing_area,
                "To create a new account you need to",
                BOX_X + X / 2,
                _y,
                0xFFFFFF,
                true,
            );
            _y += 15;
            self.font_bold.draw_centred_text_with_potential_shadow(
                drawing_area,
                "go back to the main RuneScape webpage",
                BOX_X + X / 2,
                _y,
                0xFFFFFF,
                true,
            );
            _y += 15;
            self.font_bold.draw_centred_text_with_potential_shadow(
                drawing_area,
                "and choose the red 'create account'",
                BOX_X + X / 2,
                _y,
                0xFFFFFF,
                true,
            );
            _y += 15;
            self.font_bold.draw_centred_text_with_potential_shadow(
                drawing_area,
                "button at the top right of that page.",
                BOX_X + X / 2,
                _y,
                0xFFFFFF,
                true,
            );
            let _x = BOX_X + X / 2;
            let __y = BOX_Y + Y / 2 + 50;
            self.title_button_image
                .draw(drawing_area, _x - 73, __y - 20);
            self.font_bold.draw_centred_text_with_potential_shadow(
                drawing_area,
                "Cancel",
                _x,
                __y + 5,
                0xFFFFFF,
                true,
            );
        }
    }

    fn draw_flames(&self, drawing_area: &mut DrawingArea) {
        blit_buffer(drawing_area, &self.flame_left_buffer, 0, 0, 128, 265);
        blit_buffer(drawing_area, &self.flame_right_buffer, 637, 0, 128, 265);
    }

    pub fn draw_loading_text(
        &mut self,
        drawing_area: &mut DrawingArea,
        percentage: i32,
        text: &str,
    ) {
        let loading_bar_height = Y / 2 - 18 - 20;
        self.font_bold.draw_centred_text(
            drawing_area,
            "RuneScape is loading - please wait...",
            BOX_X + X / 2,
            BOX_Y + (Y / 2 - 26 - 20),
            0xFFFFFF,
        );
        drawing_area.draw_unfilled_rectangle(
            BOX_X + X / 2 - 152,
            304,
            34,
            0x8C1111,
            BOX_Y + loading_bar_height,
        );
        drawing_area.draw_unfilled_rectangle(
            BOX_X + X / 2 - 151,
            302,
            32,
            0,
            BOX_Y + loading_bar_height + 1,
        );
        drawing_area.draw_filled_rectangle(
            BOX_X + X / 2 - 150,
            BOX_Y + loading_bar_height + 2,
            percentage * 3,
            30,
            0x8C1111,
        );
        drawing_area.draw_filled_rectangle(
            BOX_X + X / 2 - 150 + percentage * 3,
            BOX_Y + loading_bar_height + 2,
            300 - percentage * 3,
            30,
            0,
        );
        self.font_bold.draw_centred_text(
            drawing_area,
            text,
            BOX_X + X / 2,
            BOX_Y + (Y / 2 + 5 - 20),
            0xFFFFFF,
        );
    }

    pub fn handle_click(&mut self, click_x: i32, click_y: i32) {
        if self.login_screen_state == 0 {
            let x = FULL_WIDTH / 2 - 80;
            let y = FULL_HEIGHT / 2 + 20 + 20;
            if click_x >= x - 75 && click_x <= x + 75 && click_y >= y - 20 && click_y <= y + 20 {
                self.login_screen_state = 3;
                self.login_screen_focus = 0;
                return;
            }
            let x = FULL_WIDTH / 2 + 80;
            if click_x >= x - 75 && click_x <= x + 75 && click_y >= y - 20 && click_y <= y + 20 {
                self.login_message_1.clear();
                self.login_message_2 = "Enter your username & password.".to_string();
                self.login_screen_state = 2;
                self.login_screen_focus = 0;
                return;
            }
        } else if self.login_screen_state == 2 {
            let mut y = FULL_HEIGHT / 2 - 40 + 30 + 25;
            if click_y >= y - 15 && click_y < y {
                self.login_screen_focus = 0;
            }
            y += 15;
            if click_y >= y - 15 && click_y < y {
                self.login_screen_focus = 1;
            }

            let x = FULL_WIDTH / 2 - 80;
            let button_y = FULL_HEIGHT / 2 + 50 + 20;
            if click_x >= x - 75
                && click_x <= x + 75
                && click_y >= button_y - 20
                && click_y <= button_y + 20
            {
                self.login_message_1.clear();
                self.login_message_2 = "Connecting to server...".to_string();
                self.pending_login =
                    Some((self.entered_username.clone(), self.entered_password.clone()));
                return;
            }
            let x = FULL_WIDTH / 2 + 80;
            if click_x >= x - 75
                && click_x <= x + 75
                && click_y >= button_y - 20
                && click_y <= button_y + 20
            {
                self.login_screen_state = 0;
                return;
            }
        } else if self.login_screen_state == 3 {
            let x = FULL_WIDTH / 2;
            let y = FULL_HEIGHT / 2 + 50 + 20;
            if click_x >= x - 75 && click_x <= x + 75 && click_y >= y - 20 && click_y <= y + 20 {
                self.login_screen_state = 0;
            }
        }
    }

    pub fn handle_character(&mut self, character: i32) {
        const VALID_USER_PASS_CHARS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!\"\u{a3}$%^&*()-_=+[{]};:'@#~,<.>/?\\| ";
        let valid_character =
            character >= 0 && VALID_USER_PASS_CHARS.chars().any(|c| c as i32 == character);

        if self.login_screen_focus == 0 {
            if character == 8 && !self.entered_username.is_empty() {
                self.entered_username.pop();
            }
            if character == 9 || character == 10 || character == 13 {
                self.login_screen_focus = 1;
            }
            if valid_character {
                self.entered_username.push(character as u8 as char);
            }
            if self.entered_username.chars().count() > 12 {
                self.entered_username = self.entered_username.chars().take(12).collect();
            }
        } else if self.login_screen_focus == 1 {
            if character == 8 && !self.entered_password.is_empty() {
                self.entered_password.pop();
            }
            if character == 9 || character == 10 || character == 13 {
                self.login_screen_focus = 0;
            }
            if valid_character {
                self.entered_password.push(character as u8 as char);
            }
            if self.entered_password.chars().count() > 20 {
                self.entered_password = self.entered_password.chars().take(20).collect();
            }
        }
    }
}

#[allow(clippy::type_complexity)]
fn setup_background_tiles(
    title_sprite: &Sprite,
    title_sprite_mirror: &Sprite,
    logo_sprite: &Sprite,
) -> (
    RSImageProducer,
    RSImageProducer,
    RSImageProducer,
    RSImageProducer,
    RSImageProducer,
    RSImageProducer,
    RSImageProducer,
) {
    let mut top_centre = RSImageProducer::new(509, 171);
    let mut bottom_centre = RSImageProducer::new(360, 132);
    let mut login_box_left = RSImageProducer::new(360, 200);
    let mut bottom_left = RSImageProducer::new(202, 238);
    let mut bottom_right = RSImageProducer::new(203, 238);
    let mut middle_left = RSImageProducer::new(74, 94);
    let mut middle_right = RSImageProducer::new(75, 94);

    let mut da = top_centre.init_drawing_area();
    title_sprite.draw_inverse(&mut da, -128, 0);
    top_centre.finish_drawing_area(da);

    let mut da = bottom_centre.init_drawing_area();
    title_sprite.draw_inverse(&mut da, -202, -371);
    bottom_centre.finish_drawing_area(da);

    let mut da = login_box_left.init_drawing_area();
    title_sprite.draw_inverse(&mut da, -202, -171);
    login_box_left.finish_drawing_area(da);

    let mut da = bottom_left.init_drawing_area();
    title_sprite.draw_inverse(&mut da, 0, -265);
    bottom_left.finish_drawing_area(da);

    let mut da = bottom_right.init_drawing_area();
    title_sprite.draw_inverse(&mut da, -562, -265);
    bottom_right.finish_drawing_area(da);

    let mut da = middle_left.init_drawing_area();
    title_sprite.draw_inverse(&mut da, -128, -171);
    middle_left.finish_drawing_area(da);

    let mut da = middle_right.init_drawing_area();
    title_sprite.draw_inverse(&mut da, -562, -171);
    middle_right.finish_drawing_area(da);

    let mut da = top_centre.init_drawing_area();
    title_sprite_mirror.draw_inverse(&mut da, 254, 0);
    top_centre.finish_drawing_area(da);

    let mut da = bottom_centre.init_drawing_area();
    title_sprite_mirror.draw_inverse(&mut da, 180, -371);
    bottom_centre.finish_drawing_area(da);

    let mut da = login_box_left.init_drawing_area();
    title_sprite_mirror.draw_inverse(&mut da, 180, -171);
    login_box_left.finish_drawing_area(da);

    let mut da = bottom_left.init_drawing_area();
    title_sprite_mirror.draw_inverse(&mut da, 382, -265);
    bottom_left.finish_drawing_area(da);

    let mut da = bottom_right.init_drawing_area();
    title_sprite_mirror.draw_inverse(&mut da, -180, -265);
    bottom_right.finish_drawing_area(da);

    let mut da = middle_left.init_drawing_area();
    title_sprite_mirror.draw_inverse(&mut da, 254, -171);
    middle_left.finish_drawing_area(da);

    let mut da = middle_right.init_drawing_area();
    title_sprite_mirror.draw_inverse(&mut da, -180, -171);
    middle_right.finish_drawing_area(da);

    let mut da = top_centre.init_drawing_area();
    logo_sprite.draw_image(&mut da, 382 - logo_sprite.width / 2 - 128, 18);
    top_centre.finish_drawing_area(da);

    (
        top_centre,
        bottom_centre,
        login_box_left,
        bottom_left,
        bottom_right,
        middle_left,
        middle_right,
    )
}

fn initial_flame_shape() -> (Vec<i32>, Vec<i32>) {
    let mut title_flames = vec![0i32; 32768];
    let mut title_flames_temp = vec![0i32; 32768];
    for _ in 0..5000 {
        let pos = (rand_f64() * 128.0 * 256.0) as usize;
        title_flames[pos] = (rand_f64() * 256.0) as i32;
    }
    for _ in 0..20 {
        for x in 1..255 {
            for y in 1..127 {
                let pos = y + (x << 7);
                title_flames_temp[pos] = (title_flames[pos - 1]
                    + title_flames[pos + 1]
                    + title_flames[pos - 128]
                    + title_flames[pos + 128])
                    / 4;
            }
        }
        std::mem::swap(&mut title_flames, &mut title_flames_temp);
    }
    (title_flames, title_flames_temp)
}

fn crop_sprite(sprite: &Sprite, x: i32, y: i32, w: i32, h: i32) -> Vec<i32> {
    let mut out = vec![0i32; (w * h) as usize];
    for row in 0..h {
        let src_start = ((x + (y + row) * sprite.width) as usize).min(sprite.pixels.len());
        let src_end = (src_start + w as usize).min(sprite.pixels.len());
        let dst_start = (row * w) as usize;
        out[dst_start..dst_start + (src_end - src_start)]
            .copy_from_slice(&sprite.pixels[src_start..src_end]);
    }
    out
}

fn blend(colour: i32, bg: i32, strength: i32, off: i32) -> i32 {
    ((colour & 0xFF00ff)
        .wrapping_mul(strength)
        .wrapping_add((bg & 0xFF00FF).wrapping_mul(off))
        & 0xFF00FF00u32 as i32)
        .wrapping_add(
            (colour & 0xFF00)
                .wrapping_mul(strength)
                .wrapping_add((bg & 0xFF00).wrapping_mul(off))
                & 0xFF0000,
        )
        >> 8
}

fn blit_buffer(
    drawing_area: &mut DrawingArea,
    buffer: &[i32],
    dest_x: i32,
    dest_y: i32,
    w: i32,
    h: i32,
) {
    for row in 0..h {
        let src_start = (row * w) as usize;
        let dst_start = (dest_x + (dest_y + row) * drawing_area.width) as usize;
        drawing_area.pixels[dst_start..dst_start + w as usize]
            .copy_from_slice(&buffer[src_start..src_start + w as usize]);
    }
}
