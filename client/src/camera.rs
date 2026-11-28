pub struct Camera {
    pub camera_position_x: i32,
    pub camera_position_y: i32,
    pub camera_position_z: i32,
    pub camera_vertical_rotation: i32,
    pub camera_horizontal_rotation: i32,

    camera_vertical: i32,
    camera_horizontal: i32,
    camera_modification_h: i32,
    camera_modification_v: i32,
    current_camera_position_h: i32,
    current_camera_position_v: i32,
    secondary_camera_vertical: i32,

    camera_randomisation_h: i32,
    camera_randomisation_v: i32,
    camera_randomisation_a: i32,
    next_camera_randomisation_h: i32,
    next_camera_randomisation_v: i32,
    next_camera_randomisation_a: i32,
    camera_randomisation_counter: i32,

    // Rust-only QoL addition, not part of the original client (see GameScreen::handle_mouse_wheel).
    pub zoom: i32,
}

impl Default for Camera {
    fn default() -> Self {
        Camera {
            camera_position_x: 0,
            camera_position_y: 0,
            camera_position_z: 0,
            camera_vertical_rotation: 0,
            camera_horizontal_rotation: 0,
            camera_vertical: 0,
            camera_horizontal: 0,
            camera_modification_h: 0,
            camera_modification_v: 0,
            current_camera_position_h: 0,
            current_camera_position_v: 0,
            secondary_camera_vertical: 0,
            camera_randomisation_h: 0,
            camera_randomisation_v: 0,
            camera_randomisation_a: 0,
            next_camera_randomisation_h: 2,
            next_camera_randomisation_v: 2,
            next_camera_randomisation_a: 1,
            camera_randomisation_counter: 0,
            zoom: 0,
        }
    }
}

impl Camera {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn camera_vertical(&self) -> i32 {
        self.camera_vertical
    }

    pub fn camera_horizontal(&self) -> i32 {
        self.camera_horizontal
    }

    // `zoom` is added to the distance here - not part of the original formula.
    #[allow(clippy::too_many_arguments)]
    pub fn set_camera_position(
        &mut self,
        sine: &[i32],
        cosine: &[i32],
        x: i32,
        y: i32,
        z: i32,
        horizontal: i32,
        vertical: i32,
    ) {
        let vertical_difference = (2048 - vertical) & 0x7ff;
        let horizontal_difference = (2048 - horizontal) & 0x7ff;
        let mut offset_x = 0;
        let mut offset_z = 0;
        let mut offset_y = 600 + vertical * 3 + self.zoom;
        if vertical_difference != 0 {
            let s = sine[vertical_difference as usize];
            let c = cosine[vertical_difference as usize];
            let tmp = (offset_z * c - offset_y * s) >> 16;
            offset_y = (offset_z * s + offset_y * c) >> 16;
            offset_z = tmp;
        }
        if horizontal_difference != 0 {
            let s = sine[horizontal_difference as usize];
            let c = cosine[horizontal_difference as usize];
            let tmp = (offset_y * s + offset_x * c) >> 16;
            offset_y = (offset_y * c - offset_x * s) >> 16;
            offset_x = tmp;
        }
        self.camera_position_x = x - offset_x;
        self.camera_position_z = z - offset_z;
        self.camera_position_y = y - offset_y;
        self.camera_vertical_rotation = vertical;
        self.camera_horizontal_rotation = horizontal;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_standard_camera_position(
        &mut self,
        player_x: i32,
        player_y: i32,
        plane: i32,
        render_rule_flags: &[Vec<Vec<i32>>],
        vertex_heights: &[Vec<Vec<i32>>],
        key_left: bool,
        key_right: bool,
        key_up: bool,
        key_down: bool,
    ) {
        let x = player_x + self.camera_randomisation_h;
        let y = player_y + self.camera_randomisation_v;
        if self.current_camera_position_h - x < -500
            || self.current_camera_position_h - x > 500
            || self.current_camera_position_v - y < -500
            || self.current_camera_position_v - y > 500
        {
            self.current_camera_position_h = x;
            self.current_camera_position_v = y;
        }

        if self.current_camera_position_h != x {
            self.current_camera_position_h += (x - self.current_camera_position_h) / 16;
        }
        if self.current_camera_position_v != y {
            self.current_camera_position_v += (y - self.current_camera_position_v) / 16;
        }

        if key_left {
            self.camera_modification_h += (-24 - self.camera_modification_h) / 2;
        } else if key_right {
            self.camera_modification_h += (24 - self.camera_modification_h) / 2;
        } else {
            self.camera_modification_h /= 2;
        }
        if key_up {
            self.camera_modification_v += (12 - self.camera_modification_v) / 2;
        } else if key_down {
            self.camera_modification_v += (-12 - self.camera_modification_v) / 2;
        } else {
            self.camera_modification_v /= 2;
        }

        self.camera_horizontal = (self.camera_horizontal + self.camera_modification_h / 2) & 0x7ff;
        self.camera_vertical += self.camera_modification_v / 2;
        if self.camera_vertical < 128 {
            self.camera_vertical = 128;
        }
        if self.camera_vertical > 383 {
            self.camera_vertical = 383;
        }

        let maximum_x = self.current_camera_position_h >> 7;
        let maximum_y = self.current_camera_position_v >> 7;
        let draw_height = get_floor_draw_height(
            plane,
            self.current_camera_position_v,
            self.current_camera_position_h,
            render_rule_flags,
            vertex_heights,
        );
        let mut maximum_draw_height = 0;
        if maximum_x > 3 && maximum_y > 3 && maximum_x < 100 && maximum_y < 100 {
            for _x in maximum_x - 4..=maximum_x + 4 {
                for _y in maximum_y - 4..=maximum_y + 4 {
                    let mut _z = plane;
                    if _z < 3 && (render_rule_flags[1][_x as usize][_y as usize] & 2) == 2 {
                        _z += 1;
                    }
                    let h = draw_height - vertex_heights[_z as usize][_x as usize][_y as usize];
                    if h > maximum_draw_height {
                        maximum_draw_height = h;
                    }
                }
            }
        }

        let mut h = maximum_draw_height * 192;
        if h > 0x17f00 {
            h = 0x17f00;
        }
        if h < 32768 {
            h = 32768;
        }
        if h > self.secondary_camera_vertical {
            self.secondary_camera_vertical += (h - self.secondary_camera_vertical) / 24;
        } else if h < self.secondary_camera_vertical {
            self.secondary_camera_vertical += (h - self.secondary_camera_vertical) / 80;
        }
    }

    pub fn update_afk_wobble(&mut self) {
        self.camera_randomisation_counter += 1;
        if self.camera_randomisation_counter > 500 {
            self.camera_randomisation_counter = 0;
            let kind = (crate::rand_util::rand_f64() * 8.0) as i32;
            if kind & 1 == 1 {
                self.camera_randomisation_h += self.next_camera_randomisation_h;
            }
            if kind & 2 == 2 {
                self.camera_randomisation_v += self.next_camera_randomisation_v;
            }
            if kind & 4 == 4 {
                self.camera_randomisation_a += self.next_camera_randomisation_a;
            }
        }
        if self.camera_randomisation_h < -50 {
            self.next_camera_randomisation_h = 2;
        }
        if self.camera_randomisation_h > 50 {
            self.next_camera_randomisation_h = -2;
        }
        if self.camera_randomisation_v < -55 {
            self.next_camera_randomisation_v = 2;
        }
        if self.camera_randomisation_v > 55 {
            self.next_camera_randomisation_v = -2;
        }
        if self.camera_randomisation_a < -40 {
            self.next_camera_randomisation_a = 1;
        }
        if self.camera_randomisation_a > 40 {
            self.next_camera_randomisation_a = -1;
        }
    }

    pub fn update_eye_position(
        &mut self,
        sine: &[i32],
        cosine: &[i32],
        plane: i32,
        render_rule_flags: &[Vec<Vec<i32>>],
        vertex_heights: &[Vec<Vec<i32>>],
        custom_camera_active_4: bool,
        camera_amplitude_4: i32,
    ) {
        let mut vertical = self.camera_vertical;
        if self.secondary_camera_vertical / 256 > vertical {
            vertical = self.secondary_camera_vertical / 256;
        }
        if custom_camera_active_4 && camera_amplitude_4 + 128 > vertical {
            vertical = camera_amplitude_4 + 128;
        }
        let horizontal = (self.camera_horizontal + self.camera_randomisation_a) & 0x7ff;
        let pivot_z = get_floor_draw_height(
            plane,
            self.current_camera_position_v,
            self.current_camera_position_h,
            render_rule_flags,
            vertex_heights,
        ) - 50;
        self.set_camera_position(
            sine,
            cosine,
            self.current_camera_position_h,
            self.current_camera_position_v,
            pivot_z,
            horizontal,
            vertical,
        );
    }
}

pub(crate) fn get_camera_plane_cutscene(
    plane: i32,
    camera_position_x: i32,
    camera_position_y: i32,
    camera_position_z: i32,
    render_rule_flags: &[Vec<Vec<i32>>],
    vertex_heights: &[Vec<Vec<i32>>],
) -> i32 {
    let terrain_draw_height = get_floor_draw_height(
        plane,
        camera_position_y,
        camera_position_x,
        render_rule_flags,
        vertex_heights,
    );
    let camera_tile_x = camera_position_x >> 7;
    let camera_tile_y = camera_position_y >> 7;
    // See get_world_draw_plane's own comment on why this needs a bounds guard Java's never did.
    let roof_visible = (0..104).contains(&camera_tile_x)
        && (0..104).contains(&camera_tile_y)
        && (render_rule_flags[plane as usize][camera_tile_x as usize][camera_tile_y as usize] & 4)
            != 0;
    if terrain_draw_height - camera_position_z < 800 && roof_visible {
        plane
    } else {
        3
    }
}

pub(crate) fn get_world_draw_plane(
    plane: i32,
    camera_position_x: i32,
    camera_position_y: i32,
    camera_vertical_rotation: i32,
    player_x: i32,
    player_y: i32,
    render_rule_flags: &[Vec<Vec<i32>>],
) -> i32 {
    // Java's tileFlags lookup here has no bounds guard; this port's scroll-wheel zoom can push
    // the camera tile out of range, so add one.
    let visible = |x: i32, y: i32| {
        (0..104).contains(&x)
            && (0..104).contains(&y)
            && render_rule_flags[plane as usize][x as usize][y as usize] & 4 != 0
    };
    let mut world_draw_plane = 3;
    if camera_vertical_rotation < 310 {
        let mut camera_x = camera_position_x >> 7;
        let mut camera_y = camera_position_y >> 7;
        let player_tile_x = player_x >> 7;
        let player_tile_y = player_y >> 7;
        if visible(camera_x, camera_y) {
            world_draw_plane = plane;
        }
        let dx = (player_tile_x - camera_x).abs();
        let dy = (player_tile_y - camera_y).abs();
        if dx > dy {
            let unknown1 = (dy * 65536) / dx.max(1);
            let mut unknown2 = 32768;
            while camera_x != player_tile_x {
                if camera_x < player_tile_x {
                    camera_x += 1;
                } else if camera_x > player_tile_x {
                    camera_x -= 1;
                }
                if visible(camera_x, camera_y) {
                    world_draw_plane = plane;
                }
                unknown2 += unknown1;
                if unknown2 >= 65536 {
                    unknown2 -= 65536;
                    if camera_y < player_tile_y {
                        camera_y += 1;
                    } else if camera_y > player_tile_y {
                        camera_y -= 1;
                    }
                    if visible(camera_x, camera_y) {
                        world_draw_plane = plane;
                    }
                }
            }
        } else {
            let unknown1 = (dx * 65536) / dy.max(1);
            let mut unknown2 = 32768;
            while camera_y != player_tile_y {
                if camera_y < player_tile_y {
                    camera_y += 1;
                } else if camera_y > player_tile_y {
                    camera_y -= 1;
                }
                if visible(camera_x, camera_y) {
                    world_draw_plane = plane;
                }
                unknown2 += unknown1;
                if unknown2 >= 65536 {
                    unknown2 -= 65536;
                    if camera_x < player_tile_x {
                        camera_x += 1;
                    } else if camera_x > player_tile_x {
                        camera_x -= 1;
                    }
                    if visible(camera_x, camera_y) {
                        world_draw_plane = plane;
                    }
                }
            }
        }
    }
    if visible(player_x >> 7, player_y >> 7) {
        world_draw_plane = plane;
    }
    world_draw_plane
}

// Returns None everywhere Java would leave spriteDrawX/Y at their -1 sentinel.
#[allow(clippy::too_many_arguments)]
pub(crate) fn calculate_screen_position(
    plane: i32,
    mut x: i32,
    height: i32,
    mut y: i32,
    camera_position_x: i32,
    camera_position_y: i32,
    camera_position_z: i32,
    camera_vertical_rotation: i32,
    camera_horizontal_rotation: i32,
    centre_x: i32,
    centre_y: i32,
    sine: &[i32],
    cosine: &[i32],
    render_rule_flags: &[Vec<Vec<i32>>],
    vertex_heights: &[Vec<Vec<i32>>],
) -> Option<(i32, i32)> {
    if x < 128 || y < 128 || x > 13056 || y > 13056 {
        return None;
    }
    let mut z = get_floor_draw_height(plane, y, x, render_rule_flags, vertex_heights) - height;
    x -= camera_position_x;
    z -= camera_position_z;
    y -= camera_position_y;
    let sine_horizontal = sine[camera_vertical_rotation as usize];
    let cosine_horizontal = cosine[camera_vertical_rotation as usize];
    let sine_vertical = sine[camera_horizontal_rotation as usize];
    let cosine_vertical = cosine[camera_horizontal_rotation as usize];
    let mut temp = (y * sine_vertical + x * cosine_vertical) >> 16;
    y = (y * cosine_vertical - x * sine_vertical) >> 16;
    x = temp;
    temp = (z * cosine_horizontal - y * sine_horizontal) >> 16;
    y = (z * sine_horizontal + y * cosine_horizontal) >> 16;
    z = temp;
    if y >= 50 {
        Some((centre_x + (x << 9) / y, centre_y + (z << 9) / y))
    } else {
        None
    }
}

pub(crate) fn get_floor_draw_height(
    z: i32,
    y: i32,
    x: i32,
    render_rule_flags: &[Vec<Vec<i32>>],
    vertex_heights: &[Vec<Vec<i32>>],
) -> i32 {
    let ground_x = x >> 7;
    let ground_y = y >> 7;
    if ground_x < 0 || ground_y < 0 || ground_x > 103 || ground_y > 103 {
        return 0;
    }
    let mut ground_z = z;
    if ground_z < 3 && (render_rule_flags[1][ground_x as usize][ground_y as usize] & 2) == 2 {
        ground_z += 1;
    }
    let _x = x & 0x7f;
    let _y = y & 0x7f;
    let i2 = (vertex_heights[ground_z as usize][ground_x as usize][ground_y as usize] * (128 - _x)
        + vertex_heights[ground_z as usize][(ground_x + 1) as usize][ground_y as usize] * _x)
        >> 7;
    let j2 = (vertex_heights[ground_z as usize][ground_x as usize][(ground_y + 1) as usize]
        * (128 - _x)
        + vertex_heights[ground_z as usize][(ground_x + 1) as usize][(ground_y + 1) as usize] * _x)
        >> 7;
    (i2 * (128 - _y) + j2 * _y) >> 7
}
