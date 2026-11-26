// Port of Client.java's real in-game camera: setCameraPosition/setStandardCameraPosition. Java
// keeps this state as a mix of static and instance fields directly on Client; this port moves
// them into their own Camera struct (same "shared statics become an owning struct" convention
// as model.rs/animation.rs), since there's no Client god-object to hang them off of here.
//
// Not ported: the idle-wobble randomisation (cameraRandomisationH/V/A), scripted CS2 camera
// shake/cutscene channels (customCameraActive, setCutsceneCamera), and scroll/zoom input (the
// real 317 client has none - confirmed by grep, distance from the pivot is purely a function of
// pitch). Arrow-key rotate/tilt is the only input this client version actually has.
pub struct Camera {
    pub camera_position_x: i32,
    // Java's cameraPositionY/cameraPositionZ - despite the field names, WorldController's own
    // rendering math (renderPlainTile et al.) subtracts cameraPositionY from map-Y tile
    // coordinates and cameraPositionZ from vertex *heights* - i.e. Y holds the map-plane
    // position and Z holds the altitude, the reverse of what the names suggest. Kept under
    // Java's exact field names rather than renaming, since every caller elsewhere in this port
    // (WorldController::render) already expects the same x/y/z argument order Client.java
    // passes verbatim.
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
        }
    }
}

impl Camera {
    pub fn new() -> Self {
        Self::default()
    }

    // Port of Client.setCameraPosition(x,y,z,horizontal,vertical) - orbits the eye around pivot
    // (x,y,z) at yaw `horizontal`/pitch `vertical`; distance from the pivot grows linearly with
    // pitch (600 + vertical*3) since this client has no separate zoom input.
    #[allow(clippy::too_many_arguments)]
    pub fn set_camera_position(&mut self, sine: &[i32], cosine: &[i32], x: i32, y: i32, z: i32, horizontal: i32, vertical: i32) {
        let vertical_difference = (2048 - vertical) & 0x7ff;
        let horizontal_difference = (2048 - horizontal) & 0x7ff;
        let mut offset_x = 0;
        let mut offset_z = 0;
        let mut offset_y = 600 + vertical * 3;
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

    // Port of Client.setStandardCameraPosition() - eases the camera's pivot toward the local
    // player's position and its yaw/pitch toward whatever the arrow keys are pushing, then
    // computes a terrain-height-based minimum pitch so the camera doesn't dip into hills.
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
        let x = player_x;
        let y = player_y;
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
        let draw_height = get_floor_draw_height(plane, self.current_camera_position_v, self.current_camera_position_h, render_rule_flags, vertex_heights);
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

    // Port of the camera-eye-position recompute inside Client.renderGameView() (the
    // setCameraPosition call site), minus the scripted per-channel jitter (customCameraActive) -
    // out of scope, no CS2 camera scripting exists in this port.
    pub fn update_eye_position(&mut self, sine: &[i32], cosine: &[i32], plane: i32, render_rule_flags: &[Vec<Vec<i32>>], vertex_heights: &[Vec<Vec<i32>>]) {
        let mut vertical = self.camera_vertical;
        if self.secondary_camera_vertical / 256 > vertical {
            vertical = self.secondary_camera_vertical / 256;
        }
        let horizontal = self.camera_horizontal;
        let pivot_z = get_floor_draw_height(plane, self.current_camera_position_v, self.current_camera_position_h, render_rule_flags, vertex_heights) - 50;
        self.set_camera_position(sine, cosine, self.current_camera_position_h, self.current_camera_position_v, pivot_z, horizontal, vertical);
    }
}

// Port of Client.getFloorDrawHeight(z,y,x) - bilinear interpolation of the 4 surrounding
// vertex heights at a sub-tile-precision world point.
fn get_floor_draw_height(z: i32, y: i32, x: i32, render_rule_flags: &[Vec<Vec<i32>>], vertex_heights: &[Vec<Vec<i32>>]) -> i32 {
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
    let j2 = (vertex_heights[ground_z as usize][ground_x as usize][(ground_y + 1) as usize] * (128 - _x)
        + vertex_heights[ground_z as usize][(ground_x + 1) as usize][(ground_y + 1) as usize] * _x)
        >> 7;
    (i2 * (128 - _y) + j2 * _y) >> 7
}
