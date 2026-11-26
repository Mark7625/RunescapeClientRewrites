// Port of Region.java's terrain-loading slice (createRegion, loadTerrainBlock/Subblock/Tile,
// initiateVertexHeights, their pure noise/colour helpers), the static map-load object placement
// slice (loadObjectBlock/Subblock, renderObject), and forceRenderObject (the dynamic
// single-object spawn/despawn server packet, driven by game_screen.rs's despawn_game_object).
use crate::cache::buffer::Buffer;
use crate::definition::{
    AnimationSequence, FloorDefinition, GameObjectDefinition, GameObjectDefinitionIndex,
};
use crate::game_object::GameObject;
use crate::model::Animable;
use crate::rand_util::rand_f64;
use crate::rasterizer::Rasterizer;
use crate::scene::{CollisionMap, WorldController};
use crate::scene_tile::{
    get_rotated_landscape_chunk_x, get_rotated_landscape_chunk_y, get_rotated_map_chunk_x,
    get_rotated_map_chunk_y,
};

// Port of the getModelAt()/new GameObject() branch shared by every renderObject() object type -
// an animated/childed object always becomes a fresh GameObject (its model resolved fresh every
// render via its own step_animation/get_rotated_model); otherwise it resolves once, right now, to
// whatever static Model exists for `model_type` (None if that type has no model variant at all -
// see GameObjectDefinition::get_model_at's own None cases).
#[allow(clippy::too_many_arguments)]
fn make_renderable(
    object_definition: &GameObjectDefinition,
    game_object_defs: &GameObjectDefinitionIndex,
    object_id: i32,
    model_type: i32,
    face: i32,
    height_bottom_left: i32,
    height_bottom_right: i32,
    height_top_right: i32,
    height_top_left: i32,
    animations: &[AnimationSequence],
    current_tick: i32,
) -> Option<Animable> {
    if object_definition.animation_id == -1 && object_definition.child_ids.is_none() {
        let model = object_definition.get_model_at(
            game_object_defs,
            model_type,
            face,
            height_bottom_left,
            height_bottom_right,
            height_top_right,
            height_top_left,
            -1,
        )?;
        Some(Animable::from_model(model))
    } else {
        let game_object = GameObject::new(
            game_object_defs,
            object_id,
            face,
            model_type,
            height_bottom_right,
            height_top_right,
            height_bottom_left,
            height_top_left,
            object_definition.animation_id,
            true,
            current_tick,
            animations,
        );
        Some(Animable::from_game_object(game_object))
    }
}

const FACE_OFFSET_X: [i32; 4] = [1, 0, -1, 0];
const FACE_OFFSET_Y: [i32; 4] = [0, -1, 0, 1];
const WALL_CORNER_ORIENTATION: [i32; 4] = [16, 32, 64, 128];
const POWERS_OF_TWO: [i32; 4] = [1, 2, 4, 8];

pub struct Region {
    // Java's static `plane` field - defaults to 0, set by whatever's driving rendering (not by
    // Region itself) before create_region is called.
    pub plane: i32,
    // Java statics below (lowestPlane/lowMemory/randomiserHue/randomiserLightness) become plain
    // instance fields, since only one Region is ever "the current one" in this port.
    lowest_plane: i32,
    low_memory: bool,
    randomiser_hue: i32,
    randomiser_lightness: i32,
    region_size_x: i32,
    region_size_y: i32,
    // pub so Camera (camera.rs) can read terrain height/bridge data for its floor-height-based
    // minimum-pitch booster, matching Client.java reading its own `vertexHeights`/`tileFlags`
    // fields directly - Region remains the sole owner/writer.
    pub vertex_heights: Vec<Vec<Vec<i32>>>,
    pub render_rule_flags: Vec<Vec<Vec<i32>>>,
    underlay_floor_ids: Vec<Vec<Vec<i32>>>,
    overlay_floor_ids: Vec<Vec<Vec<i32>>>,
    overlay_clipping_paths: Vec<Vec<Vec<i32>>>,
    overlay_orientations: Vec<Vec<Vec<i32>>>,
    tile_shadow_intensity: Vec<Vec<Vec<i32>>>,
    tile_culling_bitsets: Vec<Vec<Vec<i32>>>,
    tile_light_intensity: Vec<Vec<i32>>,
    blended_hue: Vec<i32>,
    blended_saturation: Vec<i32>,
    blended_lightness: Vec<i32>,
    blended_hue_divisor: Vec<i32>,
    blend_direction_tracker: Vec<i32>,
}

impl Region {
    pub fn new(render_rule_flags: Vec<Vec<Vec<i32>>>, vertex_heights: Vec<Vec<Vec<i32>>>) -> Self {
        let region_size_x = 104;
        let region_size_y = 104;
        Region {
            plane: 0,
            lowest_plane: 99,
            // Java's Client.init() only calls setLowMemory() when the launch parameter "lowmem"
            // is literally "1"; a normal launch (no param, or any other value) calls
            // setHighMem(), i.e. this is false by default - matches Rasterizer::new's own default
            // in boot.rs.
            low_memory: false,
            randomiser_hue: (rand_f64() * 17.0) as i32 - 8,
            randomiser_lightness: (rand_f64() * 33.0) as i32 - 16,
            region_size_x,
            region_size_y,
            vertex_heights,
            render_rule_flags,
            underlay_floor_ids: vec![
                vec![vec![0; region_size_y as usize]; region_size_x as usize];
                4
            ],
            overlay_floor_ids: vec![
                vec![vec![0; region_size_y as usize]; region_size_x as usize];
                4
            ],
            overlay_clipping_paths: vec![
                vec![
                    vec![0; region_size_y as usize];
                    region_size_x as usize
                ];
                4
            ],
            overlay_orientations: vec![
                vec![vec![0; region_size_y as usize]; region_size_x as usize];
                4
            ],
            tile_shadow_intensity: vec![
                vec![
                    vec![0; (region_size_y + 1) as usize];
                    (region_size_x + 1) as usize
                ];
                4
            ],
            tile_culling_bitsets: vec![
                vec![
                    vec![0; (region_size_y + 1) as usize];
                    (region_size_x + 1) as usize
                ];
                4
            ],
            tile_light_intensity: vec![
                vec![0; (region_size_y + 1) as usize];
                (region_size_x + 1) as usize
            ],
            blended_hue: vec![0; region_size_y as usize],
            blended_saturation: vec![0; region_size_y as usize],
            blended_lightness: vec![0; region_size_y as usize],
            blended_hue_divisor: vec![0; region_size_y as usize],
            blend_direction_tracker: vec![0; region_size_y as usize],
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_region(
        &mut self,
        collision_map: &mut [CollisionMap],
        world_controller: &mut WorldController,
        floor_definitions: &[FloorDefinition],
        rasterizer: &mut Rasterizer,
    ) {
        for plane in 0..4 {
            for x in 0..104 {
                for y in 0..104 {
                    if (self.render_rule_flags[plane as usize][x as usize][y as usize] & 1) == 1 {
                        let mut marking_plane = plane;
                        if (self.render_rule_flags[1][x as usize][y as usize] & 2) == 2 {
                            marking_plane -= 1;
                        }
                        if marking_plane >= 0 {
                            collision_map[marking_plane as usize].mark_blocked(x, y);
                        }
                    }
                }
            }
        }

        self.randomiser_hue += (rand_f64() * 5.0) as i32 - 2;
        if self.randomiser_hue < -8 {
            self.randomiser_hue = -8;
        }
        if self.randomiser_hue > 8 {
            self.randomiser_hue = 8;
        }
        self.randomiser_lightness += (rand_f64() * 5.0) as i32 - 2;
        if self.randomiser_lightness < -16 {
            self.randomiser_lightness = -16;
        }
        if self.randomiser_lightness > 16 {
            self.randomiser_lightness = 16;
        }

        for _plane in 0..4 {
            let directional_light_intensity_initial = 96;
            let specular_distribution_factor = 768;
            let directional_light_x = -50;
            let directional_light_z = -10;
            let directional_light_y = -50;
            let directional_light_length = ((directional_light_x * directional_light_x
                + directional_light_z * directional_light_z
                + directional_light_y * directional_light_y)
                as f64)
                .sqrt() as i32;
            let specular_distribution =
                (specular_distribution_factor * directional_light_length) >> 8;

            for y in 1..self.region_size_y - 1 {
                for x in 1..self.region_size_x - 1 {
                    let height_difference_x = self.vertex_heights[_plane as usize]
                        [(x + 1) as usize][y as usize]
                        - self.vertex_heights[_plane as usize][(x - 1) as usize][y as usize];
                    let height_difference_y = self.vertex_heights[_plane as usize][x as usize]
                        [(y + 1) as usize]
                        - self.vertex_heights[_plane as usize][x as usize][(y - 1) as usize];
                    let normalised_length = ((height_difference_x * height_difference_x
                        + 0x10000
                        + height_difference_y * height_difference_y)
                        as f64)
                        .sqrt() as i32;
                    let normalised_x = (height_difference_x << 8) / normalised_length;
                    let normalised_z = 0x10000 / normalised_length;
                    let normalised_y = (height_difference_y << 8) / normalised_length;
                    let directional_light_intensity = directional_light_intensity_initial
                        + (directional_light_x * normalised_x
                            + directional_light_z * normalised_z
                            + directional_light_y * normalised_y)
                            / specular_distribution;
                    let weighted_shadow_intensity = (self.tile_shadow_intensity[_plane as usize]
                        [(x - 1) as usize][y as usize]
                        >> 2)
                        + (self.tile_shadow_intensity[_plane as usize][(x + 1) as usize]
                            [y as usize]
                            >> 3)
                        + (self.tile_shadow_intensity[_plane as usize][x as usize]
                            [(y - 1) as usize]
                            >> 2)
                        + (self.tile_shadow_intensity[_plane as usize][x as usize]
                            [(y + 1) as usize]
                            >> 3)
                        + (self.tile_shadow_intensity[_plane as usize][x as usize][y as usize]
                            >> 1);
                    self.tile_light_intensity[x as usize][y as usize] =
                        directional_light_intensity - weighted_shadow_intensity;
                }
            }

            for y in 0..self.region_size_y {
                self.blended_hue[y as usize] = 0;
                self.blended_saturation[y as usize] = 0;
                self.blended_lightness[y as usize] = 0;
                self.blended_hue_divisor[y as usize] = 0;
                self.blend_direction_tracker[y as usize] = 0;
            }

            for x in -5..self.region_size_x + 5 {
                for y in 0..self.region_size_y {
                    let positive_x = x + 5;
                    if positive_x >= 0 && positive_x < self.region_size_x {
                        let floor_id = self.underlay_floor_ids[_plane as usize]
                            [positive_x as usize][y as usize]
                            & 0xff;
                        // Rust-only bounds guard against truncated test-cache data.
                        if floor_id > 0 && (floor_id as usize) <= floor_definitions.len() {
                            let definition = &floor_definitions[(floor_id - 1) as usize];
                            self.blended_hue[y as usize] += definition.hue;
                            self.blended_saturation[y as usize] += definition.saturation;
                            self.blended_lightness[y as usize] += definition.lightness;
                            self.blended_hue_divisor[y as usize] += definition.hue_divisor;
                            self.blend_direction_tracker[y as usize] += 1;
                        }
                    }
                    let negative_x = x - 5;
                    if negative_x >= 0 && negative_x < self.region_size_x {
                        let floor_id = self.underlay_floor_ids[_plane as usize]
                            [negative_x as usize][y as usize]
                            & 0xff;
                        if floor_id > 0 && (floor_id as usize) <= floor_definitions.len() {
                            let definition = &floor_definitions[(floor_id - 1) as usize];
                            self.blended_hue[y as usize] -= definition.hue;
                            self.blended_saturation[y as usize] -= definition.saturation;
                            self.blended_lightness[y as usize] -= definition.lightness;
                            self.blended_hue_divisor[y as usize] -= definition.hue_divisor;
                            self.blend_direction_tracker[y as usize] -= 1;
                        }
                    }
                }
                if x >= 1 && x < self.region_size_x - 1 {
                    let mut hue = 0;
                    let mut saturation = 0;
                    let mut lightness = 0;
                    let mut hue_divisor = 0;
                    let mut direction = 0;
                    for y in -5..self.region_size_y + 5 {
                        let positive_y = y + 5;
                        if positive_y >= 0 && positive_y < self.region_size_y {
                            hue += self.blended_hue[positive_y as usize];
                            saturation += self.blended_saturation[positive_y as usize];
                            lightness += self.blended_lightness[positive_y as usize];
                            hue_divisor += self.blended_hue_divisor[positive_y as usize];
                            direction += self.blend_direction_tracker[positive_y as usize];
                        }
                        let negative_y = y - 5;
                        if negative_y >= 0 && negative_y < self.region_size_y {
                            hue -= self.blended_hue[negative_y as usize];
                            saturation -= self.blended_saturation[negative_y as usize];
                            lightness -= self.blended_lightness[negative_y as usize];
                            hue_divisor -= self.blended_hue_divisor[negative_y as usize];
                            direction -= self.blend_direction_tracker[negative_y as usize];
                        }
                        if y >= 1
                            && y < self.region_size_y - 1
                            && (!self.low_memory
                                || (self.render_rule_flags[0][x as usize][y as usize] & 2) != 0
                                || (self.render_rule_flags[_plane as usize][x as usize]
                                    [y as usize]
                                    & 0x10)
                                    == 0
                                    && self.get_visibility_plane(y, _plane, x) == self.plane)
                        {
                            if _plane < self.lowest_plane {
                                self.lowest_plane = _plane;
                            }
                            let underlay_floor_id = self.underlay_floor_ids[_plane as usize]
                                [x as usize][y as usize]
                                & 0xff;
                            let mut overlay_floor_id = self.overlay_floor_ids[_plane as usize]
                                [x as usize][y as usize]
                                & 0xff;
                            // Rust-only bounds guard against truncated test-cache data.
                            if overlay_floor_id as usize > floor_definitions.len() {
                                overlay_floor_id = 0;
                            }
                            if underlay_floor_id > 0 || overlay_floor_id > 0 {
                                let vertex_height_sw =
                                    self.vertex_heights[_plane as usize][x as usize][y as usize];
                                let vertex_height_se = self.vertex_heights[_plane as usize]
                                    [(x + 1) as usize][y as usize];
                                let vertex_height_ne = self.vertex_heights[_plane as usize]
                                    [(x + 1) as usize][(y + 1) as usize];
                                let vertex_height_nw = self.vertex_heights[_plane as usize]
                                    [x as usize][(y + 1) as usize];
                                let light_intensity_sw =
                                    self.tile_light_intensity[x as usize][y as usize];
                                let light_intensity_se =
                                    self.tile_light_intensity[(x + 1) as usize][y as usize];
                                let light_intensity_ne =
                                    self.tile_light_intensity[(x + 1) as usize][(y + 1) as usize];
                                let light_intensity_nw =
                                    self.tile_light_intensity[x as usize][(y + 1) as usize];
                                let mut hsl_bitset_original = -1;
                                let mut hsl_bitset_randomised = -1;
                                if underlay_floor_id > 0 {
                                    let mut h = (hue * 256) / hue_divisor;
                                    let s = saturation / direction;
                                    let mut l = lightness / direction;
                                    hsl_bitset_original = self.generate_hsl_bitset(h, s, l);
                                    h = (h + self.randomiser_hue) & 0xff;
                                    l += self.randomiser_lightness;
                                    if l < 0 {
                                        l = 0;
                                    } else if l > 255 {
                                        l = 255;
                                    }
                                    hsl_bitset_randomised = self.generate_hsl_bitset(h, s, l);
                                }
                                if _plane > 0 {
                                    let mut hide_underlay = true;
                                    if underlay_floor_id == 0
                                        && self.overlay_clipping_paths[_plane as usize][x as usize]
                                            [y as usize]
                                            != 0
                                    {
                                        hide_underlay = false;
                                    }
                                    if overlay_floor_id > 0
                                        && !floor_definitions[(overlay_floor_id - 1) as usize]
                                            .occlude
                                    {
                                        hide_underlay = false;
                                    }
                                    if hide_underlay
                                        && vertex_height_sw == vertex_height_se
                                        && vertex_height_sw == vertex_height_ne
                                        && vertex_height_sw == vertex_height_nw
                                    {
                                        self.tile_culling_bitsets[_plane as usize][x as usize]
                                            [y as usize] |= 0x924;
                                    }
                                }
                                let mut underlay_minimap_colour = 0;
                                if hsl_bitset_original != -1 {
                                    underlay_minimap_colour = rasterizer.hsl_to_rgb
                                        [mix_lightness(hsl_bitset_randomised, 96) as usize];
                                }
                                if overlay_floor_id == 0 {
                                    world_controller.render_tile(
                                        _plane,
                                        x,
                                        y,
                                        0,
                                        0,
                                        -1,
                                        vertex_height_sw,
                                        vertex_height_se,
                                        vertex_height_ne,
                                        vertex_height_nw,
                                        mix_lightness(hsl_bitset_original, light_intensity_sw),
                                        mix_lightness(hsl_bitset_original, light_intensity_se),
                                        mix_lightness(hsl_bitset_original, light_intensity_ne),
                                        mix_lightness(hsl_bitset_original, light_intensity_nw),
                                        0,
                                        0,
                                        0,
                                        0,
                                        underlay_minimap_colour,
                                        0,
                                    );
                                } else {
                                    let clipping_path = self.overlay_clipping_paths
                                        [_plane as usize][x as usize]
                                        [y as usize]
                                        + 1;
                                    let clipping_path_rotation = self.overlay_orientations
                                        [_plane as usize][x as usize]
                                        [y as usize];
                                    let definition =
                                        &floor_definitions[(overlay_floor_id - 1) as usize];
                                    let mut texture_id = definition.texture_id;
                                    let hsl_bitset;
                                    let overlay_minimap_colour;
                                    if texture_id >= 0 {
                                        overlay_minimap_colour = rasterizer
                                            .get_average_texture_colour(texture_id as usize);
                                        hsl_bitset = -1;
                                    } else if definition.rgb_colour == 0xff00ff {
                                        overlay_minimap_colour = 0;
                                        hsl_bitset = -2;
                                        texture_id = -1;
                                    } else {
                                        hsl_bitset = self.generate_hsl_bitset(
                                            definition.hue2,
                                            definition.saturation,
                                            definition.lightness,
                                        );
                                        overlay_minimap_colour = rasterizer.hsl_to_rgb[self
                                            .mix_lightness_signed(definition.hsl, 96)
                                            as usize];
                                    }
                                    world_controller.render_tile(
                                        _plane,
                                        x,
                                        y,
                                        clipping_path,
                                        clipping_path_rotation,
                                        texture_id,
                                        vertex_height_sw,
                                        vertex_height_se,
                                        vertex_height_ne,
                                        vertex_height_nw,
                                        mix_lightness(hsl_bitset_original, light_intensity_sw),
                                        mix_lightness(hsl_bitset_original, light_intensity_se),
                                        mix_lightness(hsl_bitset_original, light_intensity_ne),
                                        mix_lightness(hsl_bitset_original, light_intensity_nw),
                                        self.mix_lightness_signed(hsl_bitset, light_intensity_sw),
                                        self.mix_lightness_signed(hsl_bitset, light_intensity_se),
                                        self.mix_lightness_signed(hsl_bitset, light_intensity_ne),
                                        self.mix_lightness_signed(hsl_bitset, light_intensity_nw),
                                        underlay_minimap_colour,
                                        overlay_minimap_colour,
                                    );
                                }
                            }
                        }
                    }
                }
            }

            for y in 1..self.region_size_y - 1 {
                for x in 1..self.region_size_x - 1 {
                    let visibility_plane = self.get_visibility_plane(y, _plane, x);
                    world_controller.set_tile_logic_height(x, y, _plane, visibility_plane);
                }
            }
        }

        world_controller.shade_models(&self.vertex_heights, -10, -50, -50);
        for x in 0..self.region_size_x {
            for y in 0..self.region_size_y {
                if (self.render_rule_flags[1][x as usize][y as usize] & 2) == 2 {
                    world_controller.apply_bridge_mode(x, y);
                }
            }
        }

        let mut render_rule1 = 1;
        let mut render_rule2 = 2;
        let mut render_rule3 = 4;
        for plane in 0..4 {
            if plane > 0 {
                render_rule1 <<= 3;
                render_rule2 <<= 3;
                render_rule3 <<= 3;
            }
            for _plane in 0..=plane {
                for y in 0..=self.region_size_y {
                    for x in 0..=self.region_size_x {
                        if (self.tile_culling_bitsets[_plane as usize][x as usize][y as usize]
                            & render_rule1)
                            != 0
                        {
                            let mut lowest_occlusion_y = y;
                            let mut highest_occlusion_y = y;
                            let mut lowest_occlusion_plane = _plane;
                            let mut highest_occlusion_plane = _plane;
                            while lowest_occlusion_y > 0
                                && (self.tile_culling_bitsets[_plane as usize][x as usize]
                                    [(lowest_occlusion_y - 1) as usize]
                                    & render_rule1)
                                    != 0
                            {
                                lowest_occlusion_y -= 1;
                            }
                            while highest_occlusion_y < self.region_size_y
                                && (self.tile_culling_bitsets[_plane as usize][x as usize]
                                    [(highest_occlusion_y + 1) as usize]
                                    & render_rule1)
                                    != 0
                            {
                                highest_occlusion_y += 1;
                            }
                            'find_lowest_occlusion_plane: while lowest_occlusion_plane > 0 {
                                for occluded_y in lowest_occlusion_y..=highest_occlusion_y {
                                    if (self.tile_culling_bitsets
                                        [(lowest_occlusion_plane - 1) as usize]
                                        [x as usize][occluded_y as usize]
                                        & render_rule1)
                                        == 0
                                    {
                                        break 'find_lowest_occlusion_plane;
                                    }
                                }
                                lowest_occlusion_plane -= 1;
                            }
                            'find_highest_occlusion_plane: while highest_occlusion_plane < plane {
                                for occluded_y in lowest_occlusion_y..=highest_occlusion_y {
                                    if (self.tile_culling_bitsets
                                        [(highest_occlusion_plane + 1) as usize]
                                        [x as usize][occluded_y as usize]
                                        & render_rule1)
                                        == 0
                                    {
                                        break 'find_highest_occlusion_plane;
                                    }
                                }
                                highest_occlusion_plane += 1;
                            }
                            let occlusion_surface = ((highest_occlusion_plane + 1)
                                - lowest_occlusion_plane)
                                * ((highest_occlusion_y - lowest_occlusion_y) + 1);
                            if occlusion_surface >= 8 {
                                let highest_occlusion_vertex_height_offset = 240;
                                let highest_occlusion_vertex_height = self.vertex_heights
                                    [highest_occlusion_plane as usize]
                                    [x as usize][lowest_occlusion_y as usize]
                                    - highest_occlusion_vertex_height_offset;
                                let lowest_occlusion_vertex_height = self.vertex_heights
                                    [lowest_occlusion_plane as usize]
                                    [x as usize][lowest_occlusion_y as usize];
                                world_controller.create_culling_cluster(
                                    plane,
                                    x * 128,
                                    x * 128,
                                    highest_occlusion_y * 128 + 128,
                                    lowest_occlusion_y * 128,
                                    highest_occlusion_vertex_height,
                                    lowest_occlusion_vertex_height,
                                    1,
                                );
                                for occluded_plane in
                                    lowest_occlusion_plane..=highest_occlusion_plane
                                {
                                    for occluded_y in lowest_occlusion_y..=highest_occlusion_y {
                                        self.tile_culling_bitsets[occluded_plane as usize]
                                            [x as usize]
                                            [occluded_y as usize] &= !render_rule1;
                                    }
                                }
                            }
                        }
                        if (self.tile_culling_bitsets[plane as usize][x as usize][y as usize]
                            & render_rule2)
                            != 0
                        {
                            let mut lowest_occlusion_x = x;
                            let mut highest_occlusion_x = x;
                            let mut lowest_occlusion_plane = plane;
                            let mut highest_occlusion_plane = plane;
                            while lowest_occlusion_x > 0
                                && (self.tile_culling_bitsets[plane as usize]
                                    [(lowest_occlusion_x - 1) as usize]
                                    [y as usize]
                                    & render_rule2)
                                    != 0
                            {
                                lowest_occlusion_x -= 1;
                            }
                            while highest_occlusion_x < self.region_size_x
                                && (self.tile_culling_bitsets[plane as usize]
                                    [(highest_occlusion_x + 1) as usize]
                                    [y as usize]
                                    & render_rule2)
                                    != 0
                            {
                                highest_occlusion_x += 1;
                            }
                            'find_lowest_occlusion_plane2: while lowest_occlusion_plane > 0 {
                                for occluded_x in lowest_occlusion_x..=highest_occlusion_x {
                                    if (self.tile_culling_bitsets
                                        [(lowest_occlusion_plane - 1) as usize]
                                        [occluded_x as usize][y as usize]
                                        & render_rule2)
                                        == 0
                                    {
                                        break 'find_lowest_occlusion_plane2;
                                    }
                                }
                                lowest_occlusion_plane -= 1;
                            }
                            'find_highest_occlusion_plane2: while highest_occlusion_plane < plane {
                                for occluded_x in lowest_occlusion_x..=highest_occlusion_x {
                                    if (self.tile_culling_bitsets
                                        [(highest_occlusion_plane + 1) as usize]
                                        [occluded_x as usize][y as usize]
                                        & render_rule2)
                                        == 0
                                    {
                                        break 'find_highest_occlusion_plane2;
                                    }
                                }
                                highest_occlusion_plane += 1;
                            }
                            let occlusion_surface = ((highest_occlusion_plane + 1)
                                - lowest_occlusion_plane)
                                * ((highest_occlusion_x - lowest_occlusion_x) + 1);
                            if occlusion_surface >= 8 {
                                let highest_occlusion_vertex_height_offset = 240;
                                let highest_occlusion_vertex_height = self.vertex_heights
                                    [highest_occlusion_plane as usize]
                                    [lowest_occlusion_x as usize][y as usize]
                                    - highest_occlusion_vertex_height_offset;
                                let lowest_occlusion_vertex_height = self.vertex_heights
                                    [lowest_occlusion_plane as usize]
                                    [lowest_occlusion_x as usize][y as usize];
                                world_controller.create_culling_cluster(
                                    plane,
                                    highest_occlusion_x * 128 + 128,
                                    lowest_occlusion_x * 128,
                                    y * 128,
                                    y * 128,
                                    highest_occlusion_vertex_height,
                                    lowest_occlusion_vertex_height,
                                    2,
                                );
                                for occluded_plane in
                                    lowest_occlusion_plane..=highest_occlusion_plane
                                {
                                    for occluded_x in lowest_occlusion_x..=highest_occlusion_x {
                                        self.tile_culling_bitsets[occluded_plane as usize]
                                            [occluded_x as usize]
                                            [y as usize] &= !render_rule2;
                                    }
                                }
                            }
                        }
                        if (self.tile_culling_bitsets[plane as usize][x as usize][y as usize]
                            & render_rule3)
                            != 0
                        {
                            let mut lowest_occlusion_x = x;
                            let mut highest_occlusion_x = x;
                            let mut lowest_occlusion_y = y;
                            let mut highest_occlusion_y = y;
                            while lowest_occlusion_y > 0
                                && (self.tile_culling_bitsets[plane as usize][x as usize]
                                    [(lowest_occlusion_y - 1) as usize]
                                    & render_rule3)
                                    != 0
                            {
                                lowest_occlusion_y -= 1;
                            }
                            while highest_occlusion_y < self.region_size_y
                                && (self.tile_culling_bitsets[plane as usize][x as usize]
                                    [(highest_occlusion_y + 1) as usize]
                                    & render_rule3)
                                    != 0
                            {
                                highest_occlusion_y += 1;
                            }
                            'find_lowest_occlusion_x: while lowest_occlusion_x > 0 {
                                for occluded_y in lowest_occlusion_y..=highest_occlusion_y {
                                    if (self.tile_culling_bitsets[plane as usize]
                                        [(lowest_occlusion_x - 1) as usize]
                                        [occluded_y as usize]
                                        & render_rule3)
                                        == 0
                                    {
                                        break 'find_lowest_occlusion_x;
                                    }
                                }
                                lowest_occlusion_x -= 1;
                            }
                            'find_highest_occlusion_x: while highest_occlusion_x
                                < self.region_size_x
                            {
                                for occluded_y in lowest_occlusion_y..=highest_occlusion_y {
                                    if (self.tile_culling_bitsets[plane as usize]
                                        [(highest_occlusion_x + 1) as usize]
                                        [occluded_y as usize]
                                        & render_rule3)
                                        == 0
                                    {
                                        break 'find_highest_occlusion_x;
                                    }
                                }
                                highest_occlusion_x += 1;
                            }
                            if ((highest_occlusion_x - lowest_occlusion_x) + 1)
                                * ((highest_occlusion_y - lowest_occlusion_y) + 1)
                                >= 4
                            {
                                let lowest_occlusion_vertex_height = self.vertex_heights
                                    [plane as usize]
                                    [lowest_occlusion_x as usize]
                                    [lowest_occlusion_y as usize];
                                world_controller.create_culling_cluster(
                                    plane,
                                    highest_occlusion_x * 128 + 128,
                                    lowest_occlusion_x * 128,
                                    highest_occlusion_y * 128 + 128,
                                    lowest_occlusion_y * 128,
                                    lowest_occlusion_vertex_height,
                                    lowest_occlusion_vertex_height,
                                    4,
                                );
                                for occluded_x in lowest_occlusion_x..=highest_occlusion_x {
                                    for occluded_y in lowest_occlusion_y..=highest_occlusion_y {
                                        self.tile_culling_bitsets[plane as usize]
                                            [occluded_x as usize]
                                            [occluded_y as usize] &= !render_rule3;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    fn generate_hsl_bitset(&self, h: i32, mut s: i32, l: i32) -> i32 {
        if l > 179 {
            s /= 2;
        }
        if l > 192 {
            s /= 2;
        }
        if l > 217 {
            s /= 2;
        }
        if l > 243 {
            s /= 2;
        }
        (h / 4 << 10) + (s / 32 << 7) + l / 2
    }

    fn get_visibility_plane(&self, y: i32, plane: i32, x: i32) -> i32 {
        if (self.render_rule_flags[plane as usize][x as usize][y as usize] & 8) != 0 {
            return 0;
        }
        if plane > 0 && (self.render_rule_flags[1][x as usize][y as usize] & 2) != 0 {
            plane - 1
        } else {
            plane
        }
    }

    pub fn initiate_vertex_heights(
        &mut self,
        start_y: i32,
        count_y: i32,
        count_x: i32,
        start_x: i32,
    ) {
        for y in start_y..=start_y + count_y {
            for x in start_x..=start_x + count_x {
                if x >= 0 && x < self.region_size_x && y >= 0 && y < self.region_size_y {
                    self.tile_shadow_intensity[0][x as usize][y as usize] = 127;
                    if x == start_x && x > 0 {
                        self.vertex_heights[0][x as usize][y as usize] =
                            self.vertex_heights[0][(x - 1) as usize][y as usize];
                    }
                    if x == start_x + count_x && x < self.region_size_x - 1 {
                        self.vertex_heights[0][x as usize][y as usize] =
                            self.vertex_heights[0][(x + 1) as usize][y as usize];
                    }
                    if y == start_y && y > 0 {
                        self.vertex_heights[0][x as usize][y as usize] =
                            self.vertex_heights[0][x as usize][(y - 1) as usize];
                    }
                    if y == start_y + count_y && y < self.region_size_y - 1 {
                        self.vertex_heights[0][x as usize][y as usize] =
                            self.vertex_heights[0][x as usize][(y + 1) as usize];
                    }
                }
            }
        }
    }

    // Port of Region.regionCached() - checks whether every GameObjectDefinition referenced by
    // one region's object-placement block already has its model(s) cache-resident; Java uses
    // this to decide whether to show a loading screen while on-demand prefetch catches up before
    // building the region. Always true in practice in this port (see model::init's doc comment -
    // models resolve synchronously against the local cache, not Java's async on-demand fetch),
    // but ported in full to match Java's real walk/early-outs exactly.
    pub fn region_cached(
        &self,
        region_x: i32,
        region_y: i32,
        object_data: &[u8],
        game_object_defs: &GameObjectDefinitionIndex,
    ) -> bool {
        let mut cached = true;
        let mut stream = Buffer::new(object_data);
        let mut object_id = -1;
        loop {
            let object_id_increment = stream.get_smart_b();
            if object_id_increment == 0 {
                break;
            }
            object_id += object_id_increment;
            let mut pos = 0;
            let mut read_second_value = false;
            loop {
                if read_second_value {
                    let second_value = stream.get_smart_b();
                    if second_value == 0 {
                        break;
                    }
                    stream.get_unsigned_byte();
                } else {
                    let position_offset = stream.get_smart_b();
                    if position_offset == 0 {
                        break;
                    }
                    pos += position_offset - 1;
                    let region_offset_y = pos & 0x3f;
                    let region_offset_x = (pos >> 6) & 0x3f;
                    let object_type = stream.get_unsigned_byte() >> 2;
                    let object_x = region_offset_x + region_x;
                    let object_y = region_offset_y + region_y;
                    if object_x > 0 && object_y > 0 && object_x < 103 && object_y < 103 {
                        let object_definition = game_object_defs.get_definition(object_id);
                        if object_type != 22
                            || !self.low_memory
                            || object_definition.has_actions
                            || object_definition.unknown_attribute
                        {
                            cached &= object_definition.model_cached();
                            read_second_value = true;
                        }
                    }
                }
            }
        }
        cached
    }

    // Port of Region.passivelyRequestGameObjectModels() - walks the same object-placement block
    // asking each referenced definition to prefetch its models. No-op in practice (see
    // GameObjectDefinition::passively_request_models's own doc comment - no live post-boot
    // fetcher exists in this port to hand ids to), ported for parity with region_cached's walk.
    pub fn passively_request_game_object_models(
        object_data: &[u8],
        game_object_defs: &GameObjectDefinitionIndex,
    ) {
        let mut stream = Buffer::new(object_data);
        let mut object_id = -1;
        loop {
            let object_id_offset = stream.get_smart_b();
            if object_id_offset == 0 {
                break;
            }
            object_id += object_id_offset;
            game_object_defs
                .get_definition(object_id)
                .passively_request_models();
            loop {
                let terminate = stream.get_smart_b();
                if terminate == 0 {
                    break;
                }
                stream.get_unsigned_byte();
            }
        }
    }

    // Port of Region.loadObjectBlock() - decodes the compressed per-region object-placement list
    // (idx4 map_type 1, the "landscape" file, decompressed the same way as the terrain file).
    #[allow(clippy::too_many_arguments)]
    pub fn load_object_block(
        &mut self,
        block_x: i32,
        collision_map: &mut [CollisionMap],
        block_y: i32,
        world_controller: &mut WorldController,
        block_data: &[u8],
        game_object_defs: &GameObjectDefinitionIndex,
        animations: &[AnimationSequence],
        current_tick: i32,
    ) {
        let mut stream = Buffer::new(block_data);
        let mut object_id = -1;
        loop {
            let object_id_offset = stream.get_smart_b();
            if object_id_offset == 0 {
                break;
            }
            object_id += object_id_offset;
            let mut position = 0;
            loop {
                let position_offset = stream.get_smart_b();
                if position_offset == 0 {
                    break;
                }
                position += position_offset - 1;
                let tile_y = position & 0x3f;
                let tile_x = (position >> 6) & 0x3f;
                let tile_plane = position >> 12;
                let hash = stream.get_unsigned_byte();
                let type_ = hash >> 2;
                let orientation = hash & 3;
                let x = tile_x + block_x;
                let y = tile_y + block_y;
                if x > 0 && y > 0 && x < 103 && y < 103 {
                    let mut marking_plane = tile_plane;
                    if (self.render_rule_flags[1][x as usize][y as usize] & 2) == 2 {
                        marking_plane -= 1;
                    }
                    let collision_map_ = if marking_plane >= 0 {
                        Some(&mut collision_map[marking_plane as usize])
                    } else {
                        None
                    };
                    self.render_object(
                        y,
                        world_controller,
                        collision_map_,
                        type_,
                        tile_plane,
                        x,
                        object_id,
                        orientation,
                        game_object_defs,
                        animations,
                        current_tick,
                    );
                }
            }
        }
    }

    // Port of Region.loadObjectSubblock() - the construct-map/opcode-241 counterpart to
    // load_object_block above: reads the same object-stream format but only places objects whose
    // (plane, regionX, regionY) falls inside this particular 8x8 subblock being remapped into the
    // instanced region, rotating each object's placement through
    // get_rotated_landscape_chunk_x/y (already real, just unused until now) and its own
    // orientation by `rotation`.
    #[allow(clippy::too_many_arguments)]
    pub fn load_object_subblock(
        &mut self,
        collision_map: &mut [CollisionMap],
        world_controller: &mut WorldController,
        i: i32,
        j: i32,
        k: i32,
        object_plane: i32,
        block_data: &[u8],
        i1: i32,
        rotation: i32,
        k1: i32,
        game_object_defs: &GameObjectDefinitionIndex,
        animations: &[AnimationSequence],
        current_tick: i32,
    ) {
        let mut stream = Buffer::new(block_data);
        let mut object_id = -1;
        loop {
            let object_id_offset = stream.get_smart_b();
            if object_id_offset == 0 {
                break;
            }
            object_id += object_id_offset;
            let mut position = 0;
            loop {
                let position_offset = stream.get_smart_b();
                if position_offset == 0 {
                    break;
                }
                position += position_offset - 1;
                let region_y = position & 0x3f;
                let region_x = (position >> 6) & 0x3f;
                let plane = position >> 12;
                let hash = stream.get_unsigned_byte();
                let type_ = hash >> 2;
                let orientation = hash & 3;
                if plane == i
                    && region_x >= i1
                    && region_x < i1 + 8
                    && region_y >= k
                    && region_y < k + 8
                {
                    let object_definition = game_object_defs.get_definition(object_id);
                    let x = j + get_rotated_landscape_chunk_x(
                        rotation,
                        object_definition.size_y,
                        region_x & 7,
                        region_y & 7,
                        object_definition.size_x,
                    );
                    let y = k1
                        + get_rotated_landscape_chunk_y(
                            region_y & 7,
                            object_definition.size_y,
                            rotation,
                            object_definition.size_x,
                            region_x & 7,
                        );
                    if x > 0 && y > 0 && x < 103 && y < 103 {
                        let mut marking_plane = plane;
                        if (self.render_rule_flags[1][x as usize][y as usize] & 2) == 2 {
                            marking_plane -= 1;
                        }
                        let collision_map_ = if marking_plane >= 0 {
                            Some(&mut collision_map[marking_plane as usize])
                        } else {
                            None
                        };
                        self.render_object(
                            y,
                            world_controller,
                            collision_map_,
                            type_,
                            object_plane,
                            x,
                            object_id,
                            (orientation + rotation) & 3,
                            game_object_defs,
                            animations,
                            current_tick,
                        );
                    }
                }
            }
        }
    }

    // Port of Region.renderObject() - builds the Wall/WallDecoration/GroundDecoration/
    // InteractiveObject placement for one map object and registers it on WorldController, plus
    // this object's non-model-dependent contribution to tileShadowIntensity/tileCullingBitsets
    // (both feed createRegion()'s lighting/occlusion passes) and the type 10/11 solid-object
    // shadow footprint (needs a real Model's diagonal2DAboveOrigin, now available).
    #[allow(clippy::too_many_arguments)]
    fn render_object(
        &mut self,
        y: i32,
        world_controller: &mut WorldController,
        mut collision_map: Option<&mut CollisionMap>,
        type_: i32,
        plane: i32,
        x: i32,
        object_id: i32,
        face: i32,
        game_object_defs: &GameObjectDefinitionIndex,
        animations: &[AnimationSequence],
        current_tick: i32,
    ) {
        if self.low_memory && (self.render_rule_flags[0][x as usize][y as usize] & 2) == 0 {
            if (self.render_rule_flags[plane as usize][x as usize][y as usize] & 0x10) != 0 {
                return;
            }
            if self.get_visibility_plane(y, plane, x) != self.plane {
                return;
            }
        }
        if plane < self.lowest_plane {
            self.lowest_plane = plane;
        }
        let vertex_height_sw = self.vertex_heights[plane as usize][x as usize][y as usize];
        let vertex_height_se = self.vertex_heights[plane as usize][(x + 1) as usize][y as usize];
        let vertex_height_ne =
            self.vertex_heights[plane as usize][(x + 1) as usize][(y + 1) as usize];
        let vertex_height_nw = self.vertex_heights[plane as usize][x as usize][(y + 1) as usize];
        let draw_height =
            (vertex_height_sw + vertex_height_se + vertex_height_ne + vertex_height_nw) >> 2;
        let object_definition = game_object_defs.get_definition(object_id);
        let mut hash = x + (y << 7) + (object_id << 14) + 0x40000000;
        if !object_definition.has_actions {
            hash += 0x80000000u32 as i32;
        }
        let config = ((face << 6) + type_) as i8;

        let renderable_for = |model_type: i32, face: i32| -> Option<Animable> {
            make_renderable(
                &object_definition,
                game_object_defs,
                object_id,
                model_type,
                face,
                vertex_height_sw,
                vertex_height_se,
                vertex_height_ne,
                vertex_height_nw,
                animations,
                current_tick,
            )
        };

        if type_ == 22 {
            if self.low_memory
                && !object_definition.has_actions
                && !object_definition.unknown_attribute
            {
                return;
            }
            let renderable = renderable_for(22, face);
            world_controller.add_ground_decoration(
                x,
                y,
                plane,
                draw_height,
                hash,
                renderable,
                config,
            );
            if object_definition.solid && object_definition.has_actions {
                if let Some(cm) = collision_map.as_deref_mut() {
                    cm.mark_blocked(x, y);
                }
            }
            return;
        }
        if type_ == 10 || type_ == 11 {
            let renderable = renderable_for(10, face);
            if let Some(renderable) = renderable {
                let mut rotation = 0;
                if type_ == 11 {
                    rotation += 256;
                }
                let (size_x, size_y) = if face == 1 || face == 3 {
                    (object_definition.size_y, object_definition.size_x)
                } else {
                    (object_definition.size_x, object_definition.size_y)
                };
                let model = renderable.as_static_model().cloned();
                let placed = world_controller.add_entity_b(
                    x,
                    y,
                    plane,
                    draw_height,
                    rotation,
                    size_y,
                    size_x,
                    hash,
                    Some(renderable),
                    config,
                );
                if placed && object_definition.casts_shadow {
                    let model = model.or_else(|| {
                        object_definition.get_model_at(
                            game_object_defs,
                            10,
                            face,
                            vertex_height_sw,
                            vertex_height_se,
                            vertex_height_ne,
                            vertex_height_nw,
                            -1,
                        )
                    });
                    if let Some(model) = model {
                        for dx in 0..=size_x {
                            for dy in 0..=size_y {
                                let intensity = (model.diagonal_2d_above_origin / 4).min(30);
                                let cell = &mut self.tile_shadow_intensity[plane as usize]
                                    [(x + dx) as usize][(y + dy) as usize];
                                if intensity > *cell {
                                    *cell = intensity;
                                }
                            }
                        }
                    }
                }
            }
            if object_definition.solid {
                if let Some(cm) = collision_map.as_deref_mut() {
                    cm.mark_solid_occupant(
                        x,
                        y,
                        object_definition.size_x,
                        object_definition.size_y,
                        face,
                        object_definition.walkable,
                    );
                }
            }
            return;
        }
        if type_ >= 12 {
            let renderable = renderable_for(type_, face);
            world_controller.add_entity_b(
                x,
                y,
                plane,
                draw_height,
                0,
                1,
                1,
                hash,
                renderable,
                config,
            );
            if (12..=17).contains(&type_) && type_ != 13 && plane > 0 {
                self.tile_culling_bitsets[plane as usize][x as usize][y as usize] |= 0x924;
            }
            if object_definition.solid {
                if let Some(cm) = collision_map.as_deref_mut() {
                    cm.mark_solid_occupant(
                        x,
                        y,
                        object_definition.size_x,
                        object_definition.size_y,
                        face,
                        object_definition.walkable,
                    );
                }
            }
            return;
        }
        if type_ == 0 {
            let renderable = renderable_for(0, face);
            world_controller.add_wall(
                x,
                y,
                plane,
                draw_height,
                POWERS_OF_TWO[face as usize],
                0,
                hash,
                renderable,
                None,
                config,
            );
            match face {
                0 => {
                    if object_definition.casts_shadow {
                        self.tile_shadow_intensity[plane as usize][x as usize][y as usize] = 50;
                        self.tile_shadow_intensity[plane as usize][x as usize][(y + 1) as usize] =
                            50;
                    }
                    if object_definition.wall {
                        self.tile_culling_bitsets[plane as usize][x as usize][y as usize] |= 0x249;
                    }
                }
                1 => {
                    if object_definition.casts_shadow {
                        self.tile_shadow_intensity[plane as usize][x as usize][(y + 1) as usize] =
                            50;
                        self.tile_shadow_intensity[plane as usize][(x + 1) as usize]
                            [(y + 1) as usize] = 50;
                    }
                    if object_definition.wall {
                        self.tile_culling_bitsets[plane as usize][x as usize][(y + 1) as usize] |=
                            0x492;
                    }
                }
                2 => {
                    if object_definition.casts_shadow {
                        self.tile_shadow_intensity[plane as usize][(x + 1) as usize][y as usize] =
                            50;
                        self.tile_shadow_intensity[plane as usize][(x + 1) as usize]
                            [(y + 1) as usize] = 50;
                    }
                    if object_definition.wall {
                        self.tile_culling_bitsets[plane as usize][(x + 1) as usize][y as usize] |=
                            0x249;
                    }
                }
                _ => {
                    if object_definition.casts_shadow {
                        self.tile_shadow_intensity[plane as usize][x as usize][y as usize] = 50;
                        self.tile_shadow_intensity[plane as usize][(x + 1) as usize][y as usize] =
                            50;
                    }
                    if object_definition.wall {
                        self.tile_culling_bitsets[plane as usize][x as usize][y as usize] |= 0x492;
                    }
                }
            }
            if object_definition.solid {
                if let Some(cm) = collision_map.as_deref_mut() {
                    cm.mark_wall(y, face, x, type_, object_definition.walkable);
                }
            }
            if object_definition.offset_amplifier != 16 {
                world_controller.displace_wall_decoration(
                    y,
                    object_definition.offset_amplifier,
                    x,
                    plane,
                );
            }
            return;
        }
        if type_ == 1 {
            let renderable = renderable_for(1, face);
            world_controller.add_wall(
                x,
                y,
                plane,
                draw_height,
                WALL_CORNER_ORIENTATION[face as usize],
                0,
                hash,
                renderable,
                None,
                config,
            );
            if object_definition.casts_shadow {
                match face {
                    0 => {
                        self.tile_shadow_intensity[plane as usize][x as usize][(y + 1) as usize] =
                            50
                    }
                    1 => {
                        self.tile_shadow_intensity[plane as usize][(x + 1) as usize]
                            [(y + 1) as usize] = 50
                    }
                    2 => {
                        self.tile_shadow_intensity[plane as usize][(x + 1) as usize][y as usize] =
                            50
                    }
                    _ => self.tile_shadow_intensity[plane as usize][x as usize][y as usize] = 50,
                }
            }
            if object_definition.solid {
                if let Some(cm) = collision_map.as_deref_mut() {
                    cm.mark_wall(y, face, x, type_, object_definition.walkable);
                }
            }
            return;
        }
        if type_ == 2 {
            let orientation = (face + 1) & 3;
            let renderable1 = renderable_for(2, 4 + face);
            let renderable2 = renderable_for(2, orientation);
            world_controller.add_wall(
                x,
                y,
                plane,
                draw_height,
                POWERS_OF_TWO[face as usize],
                POWERS_OF_TWO[orientation as usize],
                hash,
                renderable1,
                renderable2,
                config,
            );
            if object_definition.wall {
                match face {
                    0 => {
                        self.tile_culling_bitsets[plane as usize][x as usize][y as usize] |= 0x249;
                        self.tile_culling_bitsets[plane as usize][x as usize][(y + 1) as usize] |=
                            0x492;
                    }
                    1 => {
                        self.tile_culling_bitsets[plane as usize][x as usize][(y + 1) as usize] |=
                            0x492;
                        self.tile_culling_bitsets[plane as usize][(x + 1) as usize][y as usize] |=
                            0x249;
                    }
                    2 => {
                        self.tile_culling_bitsets[plane as usize][(x + 1) as usize][y as usize] |=
                            0x249;
                        self.tile_culling_bitsets[plane as usize][x as usize][y as usize] |= 0x492;
                    }
                    _ => {
                        self.tile_culling_bitsets[plane as usize][x as usize][y as usize] |= 0x492;
                        self.tile_culling_bitsets[plane as usize][x as usize][y as usize] |= 0x249;
                    }
                }
            }
            if object_definition.solid {
                if let Some(cm) = collision_map.as_deref_mut() {
                    cm.mark_wall(y, face, x, type_, object_definition.walkable);
                }
            }
            if object_definition.offset_amplifier != 16 {
                world_controller.displace_wall_decoration(
                    y,
                    object_definition.offset_amplifier,
                    x,
                    plane,
                );
            }
            return;
        }
        if type_ == 3 {
            let renderable = renderable_for(3, face);
            world_controller.add_wall(
                x,
                y,
                plane,
                draw_height,
                WALL_CORNER_ORIENTATION[face as usize],
                0,
                hash,
                renderable,
                None,
                config,
            );
            if object_definition.casts_shadow {
                match face {
                    0 => {
                        self.tile_shadow_intensity[plane as usize][x as usize][(y + 1) as usize] =
                            50
                    }
                    1 => {
                        self.tile_shadow_intensity[plane as usize][(x + 1) as usize]
                            [(y + 1) as usize] = 50
                    }
                    2 => {
                        self.tile_shadow_intensity[plane as usize][(x + 1) as usize][y as usize] =
                            50
                    }
                    _ => self.tile_shadow_intensity[plane as usize][x as usize][y as usize] = 50,
                }
            }
            if object_definition.solid {
                if let Some(cm) = collision_map.as_deref_mut() {
                    cm.mark_wall(y, face, x, type_, object_definition.walkable);
                }
            }
            return;
        }
        if type_ == 9 {
            let renderable = renderable_for(type_, face);
            world_controller.add_entity_b(
                x,
                y,
                plane,
                draw_height,
                0,
                1,
                1,
                hash,
                renderable,
                config,
            );
            if object_definition.solid {
                if let Some(cm) = collision_map.as_deref_mut() {
                    cm.mark_solid_occupant(
                        x,
                        y,
                        object_definition.size_x,
                        object_definition.size_y,
                        face,
                        object_definition.walkable,
                    );
                }
            }
            return;
        }
        // Port of the adjustToTerrain vertex-height rotation by `face` - the type 4-8
        // wall-decoration model lookups below all pass face=0 (matching Java's own hardcoded
        // `getModelAt(4, 0, ...)`/`new GameObject(..., 0, 4, ...)` in every one of these
        // branches), so a terrain-adjusted decoration instead gets a terrain-conforming mesh by
        // rotating which corner height maps to which vertex before the lookup.
        let mut rotated_sw = vertex_height_sw;
        let mut rotated_se = vertex_height_se;
        let mut rotated_ne = vertex_height_ne;
        let mut rotated_nw = vertex_height_nw;
        if object_definition.adjust_to_terrain {
            match face {
                1 => {
                    let temp = rotated_nw;
                    rotated_nw = rotated_ne;
                    rotated_ne = rotated_se;
                    rotated_se = rotated_sw;
                    rotated_sw = temp;
                }
                2 => {
                    std::mem::swap(&mut rotated_nw, &mut rotated_se);
                    std::mem::swap(&mut rotated_ne, &mut rotated_sw);
                }
                3 => {
                    let temp = rotated_nw;
                    rotated_nw = rotated_sw;
                    rotated_sw = rotated_se;
                    rotated_se = rotated_ne;
                    rotated_ne = temp;
                }
                _ => {}
            }
        }
        let renderable_for_decoration = || -> Option<Animable> {
            make_renderable(
                &object_definition,
                game_object_defs,
                object_id,
                4,
                0,
                rotated_sw,
                rotated_se,
                rotated_ne,
                rotated_nw,
                animations,
                current_tick,
            )
        };

        if type_ == 4 {
            let renderable = renderable_for_decoration();
            world_controller.add_wall_decoration(
                x,
                y,
                plane,
                draw_height,
                0,
                0,
                face * 512,
                hash,
                renderable,
                config,
                POWERS_OF_TWO[face as usize],
            );
            return;
        }
        if type_ == 5 {
            let mut offset_amplifier = 16;
            let wall_hash = world_controller.get_wall_object_hash(x, y, plane);
            if wall_hash > 0 {
                offset_amplifier = game_object_defs
                    .get_definition(wall_hash >> 14 & 0x7fff)
                    .offset_amplifier;
            }
            let renderable = renderable_for_decoration();
            world_controller.add_wall_decoration(
                x,
                y,
                plane,
                draw_height,
                FACE_OFFSET_X[face as usize] * offset_amplifier,
                FACE_OFFSET_Y[face as usize] * offset_amplifier,
                face * 512,
                hash,
                renderable,
                config,
                POWERS_OF_TWO[face as usize],
            );
            return;
        }
        if type_ == 6 {
            let renderable = renderable_for_decoration();
            world_controller.add_wall_decoration(
                x,
                y,
                plane,
                draw_height,
                0,
                0,
                face,
                hash,
                renderable,
                config,
                256,
            );
            return;
        }
        if type_ == 7 {
            let renderable = renderable_for_decoration();
            world_controller.add_wall_decoration(
                x,
                y,
                plane,
                draw_height,
                0,
                0,
                face,
                hash,
                renderable,
                config,
                512,
            );
            return;
        }
        if type_ == 8 {
            let renderable = renderable_for_decoration();
            world_controller.add_wall_decoration(
                x,
                y,
                plane,
                draw_height,
                0,
                0,
                face,
                hash,
                renderable,
                config,
                768,
            );
        }
    }

    fn mix_lightness_signed(&self, hsl: i32, mut lightness: i32) -> i32 {
        if hsl == -2 {
            return 0xbc614e;
        }
        if hsl == -1 {
            if lightness < 0 {
                lightness = 0;
            } else if lightness > 127 {
                lightness = 127;
            }
            lightness = 127 - lightness;
            return lightness;
        }
        lightness = (lightness * (hsl & 0x7f)) / 128;
        if lightness < 2 {
            lightness = 2;
        } else if lightness > 126 {
            lightness = 126;
        }
        (hsl & 0xff80) + lightness
    }

    #[allow(clippy::too_many_arguments)]
    pub fn load_terrain_block(
        &mut self,
        block_data: &[u8],
        block_y: i32,
        block_x: i32,
        k: i32,
        l: i32,
        collision_map: &mut [CollisionMap],
        cosine: &[i32],
    ) {
        for plane in 0..4 {
            for tile_x in 0..64 {
                for tile_y in 0..64 {
                    if block_x + tile_x > 0
                        && block_x + tile_x < 103
                        && block_y + tile_y > 0
                        && block_y + tile_y < 103
                    {
                        collision_map[plane as usize].clipping_data[(block_x + tile_x) as usize]
                            [(block_y + tile_y) as usize] &= 0xfeffffffu32 as i32;
                    }
                }
            }
        }
        let mut stream = Buffer::new(block_data);
        for plane in 0..4 {
            for tile_x in 0..64 {
                for tile_y in 0..64 {
                    self.load_terrain_tile(
                        tile_y + block_y,
                        l,
                        &mut stream,
                        tile_x + block_x,
                        plane,
                        0,
                        k,
                        cosine,
                    );
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn load_terrain_subblock(
        &mut self,
        sub_block_z: i32,
        rotation: i32,
        collision_map: &mut [CollisionMap],
        map_region_x: i32,
        sub_block_x: i32,
        terrain_data: &[u8],
        sub_block_y: i32,
        block_plane: i32,
        map_region_y: i32,
        cosine: &[i32],
    ) {
        for region_x in 0..8 {
            for region_y in 0..8 {
                if map_region_x + region_x > 0
                    && map_region_x + region_x < 103
                    && map_region_y + region_y > 0
                    && map_region_y + region_y < 103
                {
                    collision_map[block_plane as usize].clipping_data
                        [(map_region_x + region_x) as usize]
                        [(map_region_y + region_y) as usize] &= 0xfeffffffu32 as i32;
                }
            }
        }
        let mut terrain_data_stream = Buffer::new(terrain_data);
        for plane in 0..4 {
            for region_x in 0..64 {
                for region_y in 0..64 {
                    if plane == sub_block_z
                        && region_x >= sub_block_x
                        && region_x < sub_block_x + 8
                        && region_y >= sub_block_y
                        && region_y < sub_block_y + 8
                    {
                        self.load_terrain_tile(
                            map_region_y
                                + get_rotated_map_chunk_y(region_y & 7, rotation, region_x & 7),
                            0,
                            &mut terrain_data_stream,
                            map_region_x
                                + get_rotated_map_chunk_x(rotation, region_y & 7, region_x & 7),
                            block_plane,
                            rotation,
                            0,
                            cosine,
                        );
                    } else {
                        self.load_terrain_tile(
                            -1,
                            0,
                            &mut terrain_data_stream,
                            -1,
                            0,
                            0,
                            0,
                            cosine,
                        );
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn load_terrain_tile(
        &mut self,
        tile_y: i32,
        offset_y: i32,
        stream: &mut Buffer,
        tile_x: i32,
        tile_z: i32,
        i1: i32,
        offset_x: i32,
        cosine: &[i32],
    ) {
        if tile_x >= 0 && tile_x < 104 && tile_y >= 0 && tile_y < 104 {
            self.render_rule_flags[tile_z as usize][tile_x as usize][tile_y as usize] = 0;
            loop {
                // Rust-only guard against truncated terrain data (Java would crash here).
                if stream.position >= stream.data.len() {
                    return;
                }
                let value = stream.get_unsigned_byte();
                if value == 0 {
                    if tile_z == 0 {
                        self.vertex_heights[0][tile_x as usize][tile_y as usize] =
                            -calculate_vertex_height(
                                0xe3b7b + tile_x + offset_x,
                                0x87cce + tile_y + offset_y,
                                cosine,
                            ) * 8;
                        return;
                    } else {
                        self.vertex_heights[tile_z as usize][tile_x as usize][tile_y as usize] =
                            self.vertex_heights[(tile_z - 1) as usize][tile_x as usize]
                                [tile_y as usize]
                                - 240;
                        return;
                    }
                }
                if value == 1 {
                    if stream.position >= stream.data.len() {
                        return;
                    }
                    let mut height = stream.get_unsigned_byte();
                    if height == 1 {
                        height = 0;
                    }
                    if tile_z == 0 {
                        self.vertex_heights[0][tile_x as usize][tile_y as usize] = -height * 8;
                        return;
                    } else {
                        self.vertex_heights[tile_z as usize][tile_x as usize][tile_y as usize] =
                            self.vertex_heights[(tile_z - 1) as usize][tile_x as usize]
                                [tile_y as usize]
                                - height * 8;
                        return;
                    }
                }
                if value <= 49 {
                    if stream.position >= stream.data.len() {
                        return;
                    }
                    self.overlay_floor_ids[tile_z as usize][tile_x as usize][tile_y as usize] =
                        stream.get() as i32;
                    self.overlay_clipping_paths[tile_z as usize][tile_x as usize]
                        [tile_y as usize] = (((value - 2) / 4) as i8) as i32;
                    self.overlay_orientations[tile_z as usize][tile_x as usize][tile_y as usize] =
                        ((((value - 2) + i1) & 3) as i8) as i32;
                } else if value <= 81 {
                    self.render_rule_flags[tile_z as usize][tile_x as usize][tile_y as usize] =
                        ((value - 49) as i8) as i32;
                } else {
                    self.underlay_floor_ids[tile_z as usize][tile_x as usize][tile_y as usize] =
                        ((value - 81) as i8) as i32;
                }
            }
        }
        loop {
            if stream.position >= stream.data.len() {
                return;
            }
            let value = stream.get_unsigned_byte();
            if value == 0 {
                break;
            }
            if value == 1 {
                if stream.position < stream.data.len() {
                    stream.get_unsigned_byte();
                }
                return;
            }
            if value <= 49 && stream.position < stream.data.len() {
                stream.get_unsigned_byte();
            }
        }
    }
}

// Port of Region.forceRenderObject() - the dynamic single-object spawn counterpart to
// Region::render_object's static map-load placement, driven by despawn_game_object
// (game_object.rs) when the server adds/replaces/removes an object after region load. Unlike
// render_object, this never touches tile_shadow_intensity/tile_culling_bitsets (those are purely
// a static-load-time precomputation Java's own forceRenderObject never does either), never checks
// the low_memory visibility gate, and doesn't track lowest_plane - all genuine differences from
// render_object, not omissions, confirmed against the real Java source.
#[allow(clippy::too_many_arguments)]
pub fn force_render_object(
    world_controller: &mut WorldController,
    face: i32,
    y: i32,
    type_: i32,
    plane: i32,
    collision_map: &mut CollisionMap,
    vertex_heights: &[Vec<Vec<i32>>],
    x: i32,
    object_id: i32,
    z: i32,
    game_object_defs: &GameObjectDefinitionIndex,
    animations: &[AnimationSequence],
    current_tick: i32,
) {
    let vertex_height_sw = vertex_heights[plane as usize][x as usize][y as usize];
    let vertex_height_se = vertex_heights[plane as usize][(x + 1) as usize][y as usize];
    let vertex_height_ne = vertex_heights[plane as usize][(x + 1) as usize][(y + 1) as usize];
    let vertex_height_nw = vertex_heights[plane as usize][x as usize][(y + 1) as usize];
    let draw_height =
        (vertex_height_sw + vertex_height_se + vertex_height_ne + vertex_height_nw) >> 2;
    let object_definition = game_object_defs.get_definition(object_id);
    let mut hash = x + (y << 7) + (object_id << 14) + 0x40000000;
    if !object_definition.has_actions {
        hash += 0x80000000u32 as i32;
    }
    let config = ((face << 6) + type_) as i8;

    let renderable_for = |model_type: i32, face: i32| -> Option<Animable> {
        make_renderable(
            &object_definition,
            game_object_defs,
            object_id,
            model_type,
            face,
            vertex_height_sw,
            vertex_height_se,
            vertex_height_ne,
            vertex_height_nw,
            animations,
            current_tick,
        )
    };

    if type_ == 22 {
        let renderable = renderable_for(22, face);
        world_controller.add_ground_decoration(x, y, z, draw_height, hash, renderable, config);
        if object_definition.solid && object_definition.has_actions {
            collision_map.mark_blocked(x, y);
        }
        return;
    }
    if type_ == 10 || type_ == 11 {
        let renderable = renderable_for(10, face);
        if let Some(renderable) = renderable {
            let mut rotation = 0;
            if type_ == 11 {
                rotation += 256;
            }
            let (size_x, size_y) = if face == 1 || face == 3 {
                (object_definition.size_y, object_definition.size_x)
            } else {
                (object_definition.size_x, object_definition.size_y)
            };
            world_controller.add_entity_b(
                x,
                y,
                z,
                draw_height,
                rotation,
                size_y,
                size_x,
                hash,
                Some(renderable),
                config,
            );
        }
        if object_definition.solid {
            collision_map.mark_solid_occupant(
                x,
                y,
                object_definition.size_x,
                object_definition.size_y,
                face,
                object_definition.walkable,
            );
        }
        return;
    }
    if type_ >= 12 {
        let renderable = renderable_for(type_, face);
        world_controller.add_entity_b(x, y, z, draw_height, 0, 1, 1, hash, renderable, config);
        if object_definition.solid {
            collision_map.mark_solid_occupant(
                x,
                y,
                object_definition.size_x,
                object_definition.size_y,
                face,
                object_definition.walkable,
            );
        }
        return;
    }
    if type_ == 0 {
        let renderable = renderable_for(0, face);
        world_controller.add_wall(
            x,
            y,
            z,
            draw_height,
            POWERS_OF_TWO[face as usize],
            0,
            hash,
            renderable,
            None,
            config,
        );
        if object_definition.solid {
            collision_map.mark_wall(y, face, x, type_, object_definition.walkable);
        }
        return;
    }
    if type_ == 1 {
        let renderable = renderable_for(1, face);
        world_controller.add_wall(
            x,
            y,
            z,
            draw_height,
            WALL_CORNER_ORIENTATION[face as usize],
            0,
            hash,
            renderable,
            None,
            config,
        );
        if object_definition.solid {
            collision_map.mark_wall(y, face, x, type_, object_definition.walkable);
        }
        return;
    }
    if type_ == 2 {
        let orientation = (face + 1) & 3;
        let renderable1 = renderable_for(2, 4 + face);
        let renderable2 = renderable_for(2, orientation);
        world_controller.add_wall(
            x,
            y,
            z,
            draw_height,
            POWERS_OF_TWO[face as usize],
            POWERS_OF_TWO[orientation as usize],
            hash,
            renderable1,
            renderable2,
            config,
        );
        if object_definition.solid {
            collision_map.mark_wall(y, face, x, type_, object_definition.walkable);
        }
        return;
    }
    if type_ == 3 {
        let renderable = renderable_for(3, face);
        world_controller.add_wall(
            x,
            y,
            z,
            draw_height,
            WALL_CORNER_ORIENTATION[face as usize],
            0,
            hash,
            renderable,
            None,
            config,
        );
        if object_definition.solid {
            collision_map.mark_wall(y, face, x, type_, object_definition.walkable);
        }
        return;
    }
    if type_ == 9 {
        let renderable = renderable_for(type_, face);
        world_controller.add_entity_b(x, y, z, draw_height, 0, 1, 1, hash, renderable, config);
        if object_definition.solid {
            collision_map.mark_solid_occupant(
                x,
                y,
                object_definition.size_x,
                object_definition.size_y,
                face,
                object_definition.walkable,
            );
        }
        return;
    }
    let mut rotated_sw = vertex_height_sw;
    let mut rotated_se = vertex_height_se;
    let mut rotated_ne = vertex_height_ne;
    let mut rotated_nw = vertex_height_nw;
    if object_definition.adjust_to_terrain {
        match face {
            1 => {
                let temp = rotated_nw;
                rotated_nw = rotated_ne;
                rotated_ne = rotated_se;
                rotated_se = rotated_sw;
                rotated_sw = temp;
            }
            2 => {
                std::mem::swap(&mut rotated_nw, &mut rotated_se);
                std::mem::swap(&mut rotated_ne, &mut rotated_sw);
            }
            3 => {
                let temp = rotated_nw;
                rotated_nw = rotated_sw;
                rotated_sw = rotated_se;
                rotated_se = rotated_ne;
                rotated_ne = temp;
            }
            _ => {}
        }
    }
    let renderable_for_decoration = || -> Option<Animable> {
        make_renderable(
            &object_definition,
            game_object_defs,
            object_id,
            4,
            0,
            rotated_sw,
            rotated_se,
            rotated_ne,
            rotated_nw,
            animations,
            current_tick,
        )
    };

    if type_ == 4 {
        let renderable = renderable_for_decoration();
        world_controller.add_wall_decoration(
            x,
            y,
            z,
            draw_height,
            0,
            0,
            face * 512,
            hash,
            renderable,
            config,
            POWERS_OF_TWO[face as usize],
        );
        return;
    }
    if type_ == 5 {
        let mut offset_amplifier = 16;
        let wall_hash = world_controller.get_wall_object_hash(x, y, z);
        if wall_hash > 0 {
            offset_amplifier = game_object_defs
                .get_definition(wall_hash >> 14 & 0x7fff)
                .offset_amplifier;
        }
        let renderable = renderable_for_decoration();
        world_controller.add_wall_decoration(
            x,
            y,
            z,
            draw_height,
            FACE_OFFSET_X[face as usize] * offset_amplifier,
            FACE_OFFSET_Y[face as usize] * offset_amplifier,
            face * 512,
            hash,
            renderable,
            config,
            POWERS_OF_TWO[face as usize],
        );
        return;
    }
    if type_ == 6 {
        let renderable = renderable_for_decoration();
        world_controller.add_wall_decoration(
            x,
            y,
            z,
            draw_height,
            0,
            0,
            face,
            hash,
            renderable,
            config,
            256,
        );
        return;
    }
    if type_ == 7 {
        let renderable = renderable_for_decoration();
        world_controller.add_wall_decoration(
            x,
            y,
            z,
            draw_height,
            0,
            0,
            face,
            hash,
            renderable,
            config,
            512,
        );
        return;
    }
    if type_ == 8 {
        let renderable = renderable_for_decoration();
        world_controller.add_wall_decoration(
            x,
            y,
            z,
            draw_height,
            0,
            0,
            face,
            hash,
            renderable,
            config,
            768,
        );
    }
}

// Port of Region.modelTypeCached() - remaps a type-11 (tall solid object, second rotation) to its
// type-10 model, and any type 5-8 (wall decoration sub-flavour) to its shared type-4 model, before
// checking GameObjectDefinition's own model cache - matches every object-type-to-model-type
// collapse already seen in render_object/force_render_object above. Used by
// game_screen.rs::spawn_game_objects to gate a spawn/despawn on the target model actually being
// resolvable yet.
pub fn model_type_cached(
    game_object_defs: &GameObjectDefinitionIndex,
    object_id: i32,
    mut type_: i32,
) -> bool {
    if type_ == 11 {
        type_ = 10;
    }
    if (5..=8).contains(&type_) {
        type_ = 4;
    }
    game_object_defs
        .get_definition(object_id)
        .model_type_cached(type_)
}

fn calculate_noise(x: i32, seed: i32) -> i32 {
    let mut n = x.wrapping_add(seed.wrapping_mul(57));
    n = (n << 13) ^ n;
    let noise = (n
        .wrapping_mul(n.wrapping_mul(n).wrapping_mul(15731).wrapping_add(0xc0ae5))
        .wrapping_add(0x5208dd0d))
        & 0x7fffffff;
    (noise >> 19) & 0xff
}

fn calculate_vertex_height(x: i32, y: i32, cosine: &[i32]) -> i32 {
    let mut vertex_height = (method176(x + 45365, y + 0x16713, 4, cosine) - 128)
        + ((method176(x + 10294, y + 37821, 2, cosine) - 128) >> 1)
        + ((method176(x, y, 1, cosine) - 128) >> 2);
    vertex_height = (vertex_height as f64 * 0.29999999999999999) as i32 + 35;
    if vertex_height < 10 {
        vertex_height = 10;
    } else if vertex_height > 60 {
        vertex_height = 60;
    }
    vertex_height
}

fn interpolate(a: i32, b: i32, delta: i32, delta_scale: i32, cosine: &[i32]) -> i32 {
    let f = (0x10000 - cosine[((delta * 1024) / delta_scale) as usize]) >> 1;
    ((a * (0x10000 - f)) >> 16) + ((b * f) >> 16)
}

// method176 is genuinely unnamed/obfuscated in Java with no inferrable meaning beyond "noise
// interpolation at a given octave scale" (deltaScale), so the opaque name is kept as-is.
fn method176(delta_x: i32, delta_y: i32, delta_scale: i32, cosine: &[i32]) -> i32 {
    let x = delta_x / delta_scale;
    let delta_primary = delta_x & (delta_scale - 1);
    let y = delta_y / delta_scale;
    let delta_secondary = delta_y & (delta_scale - 1);
    let noise_sw = random_noise_weighed_sum(x, y);
    let noise_se = random_noise_weighed_sum(x + 1, y);
    let noise_ne = random_noise_weighed_sum(x, y + 1);
    let noise_nw = random_noise_weighed_sum(x + 1, y + 1);
    let interpolation_a = interpolate(noise_sw, noise_se, delta_primary, delta_scale, cosine);
    let interpolation_b = interpolate(noise_ne, noise_nw, delta_primary, delta_scale, cosine);
    interpolate(
        interpolation_a,
        interpolation_b,
        delta_secondary,
        delta_scale,
        cosine,
    )
}

fn mix_lightness(hsl: i32, mut lightness: i32) -> i32 {
    if hsl == -1 {
        return 0xbc614e;
    }
    lightness = (lightness * (hsl & 0x7f)) / 128;
    if lightness < 2 {
        lightness = 2;
    } else if lightness > 126 {
        lightness = 126;
    }
    (hsl & 0xff80) + lightness
}

fn random_noise_weighed_sum(x: i32, y: i32) -> i32 {
    let v_dist2 = calculate_noise(x - 1, y - 1)
        + calculate_noise(x + 1, y - 1)
        + calculate_noise(x - 1, y + 1)
        + calculate_noise(x + 1, y + 1);
    let v_dist1 = calculate_noise(x - 1, y)
        + calculate_noise(x + 1, y)
        + calculate_noise(x, y - 1)
        + calculate_noise(x, y + 1);
    let v_local = calculate_noise(x, y);
    v_dist2 / 16 + v_dist1 / 8 + v_local / 4
}
