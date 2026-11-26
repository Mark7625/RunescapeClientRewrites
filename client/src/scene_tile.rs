use std::cell::RefCell;
use std::rc::Rc;

use crate::scene_object::{
    GroundDecoration, GroundItemTile, InteractiveObject, Wall, WallDecoration,
};

// See scene_object.rs's own InteractiveObject doc comment for why this is shared rather than
// owned per tile slot.
pub type SharedEntity = Rc<RefCell<InteractiveObject>>;

// Port of scene::tile::PlainTile.java - a flat (unshaped) tile's render colours/texture.
#[derive(Clone)]
pub struct PlainTile {
    pub colour_a: i32,
    pub colour_b: i32,
    pub colour_c: i32,
    pub colour_d: i32,
    pub texture: i32,
    pub flat: bool,
    pub colour_rgb: i32,
}

impl PlainTile {
    pub fn new(
        colour_a: i32,
        colour_b: i32,
        colour_c: i32,
        colour_d: i32,
        colour_rgb: i32,
        texture: i32,
        flat: bool,
    ) -> Self {
        PlainTile {
            colour_a,
            colour_b,
            colour_c,
            colour_d,
            texture,
            flat,
            colour_rgb,
        }
    }
}

const SHAPED_TILE_POINT_DATA: [&[i32]; 13] = [
    &[1, 3, 5, 7],
    &[1, 3, 5, 7],
    &[1, 3, 5, 7],
    &[1, 3, 5, 7, 6],
    &[1, 3, 5, 7, 6],
    &[1, 3, 5, 7, 6],
    &[1, 3, 5, 7, 6],
    &[1, 3, 5, 7, 2, 6],
    &[1, 3, 5, 7, 2, 8],
    &[1, 3, 5, 7, 2, 8],
    &[1, 3, 5, 7, 11, 12],
    &[1, 3, 5, 7, 11, 12],
    &[1, 3, 5, 7, 13, 14],
];

const SHAPED_TILE_ELEMENT_DATA: [&[i32]; 13] = [
    &[0, 1, 2, 3, 0, 0, 1, 3],
    &[1, 1, 2, 3, 1, 0, 1, 3],
    &[0, 1, 2, 3, 1, 0, 1, 3],
    &[0, 0, 1, 2, 0, 0, 2, 4, 1, 0, 4, 3],
    &[0, 0, 1, 4, 0, 0, 4, 3, 1, 1, 2, 4],
    &[0, 0, 4, 3, 1, 0, 1, 2, 1, 0, 2, 4],
    &[0, 1, 2, 4, 1, 0, 1, 4, 1, 0, 4, 3],
    &[0, 4, 1, 2, 0, 4, 2, 5, 1, 0, 4, 5, 1, 0, 5, 3],
    &[0, 4, 1, 2, 0, 4, 2, 3, 0, 4, 3, 5, 1, 0, 4, 5],
    &[0, 0, 4, 5, 1, 4, 1, 2, 1, 4, 2, 3, 1, 4, 3, 5],
    &[
        0, 0, 1, 5, 0, 1, 4, 5, 0, 1, 2, 4, 1, 0, 5, 3, 1, 5, 4, 3, 1, 4, 2, 3,
    ],
    &[
        1, 0, 1, 5, 1, 1, 4, 5, 1, 1, 2, 4, 0, 0, 5, 3, 0, 5, 4, 3, 0, 4, 2, 3,
    ],
    &[
        1, 0, 5, 4, 1, 0, 1, 5, 0, 0, 4, 3, 0, 4, 5, 3, 0, 5, 2, 3, 0, 1, 2, 5,
    ],
];

const TILE_WIDTH: i32 = 128;

// Port of scene::tile::ShapedTile.java - builds a shaped (non-flat) tile's triangle mesh from
// its 4 corner heights/colours. Pure geometry math with no rendering call of its own (nothing
// here touches Rasterizer/DrawingArea), so it's ported in full rather than stubbed.
#[derive(Clone)]
pub struct ShapedTile {
    pub vertex_x: Vec<i32>,
    pub vertex_y: Vec<i32>,
    pub vertex_z: Vec<i32>,
    pub triangle_hsl_a: Vec<i32>,
    pub triangle_hsl_b: Vec<i32>,
    pub triangle_hsl_c: Vec<i32>,
    pub triangle_a: Vec<i32>,
    pub triangle_b: Vec<i32>,
    pub triangle_c: Vec<i32>,
    pub triangle_texture: Option<Vec<i32>>,
    pub flat: bool,
    pub shape: i32,
    pub rotation: i32,
    pub underlay_rgb: i32,
    pub overlay_rgb: i32,
}

impl ShapedTile {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        tile_x: i32,
        height_sw: i32,
        height_se: i32,
        height_nw: i32,
        height_ne: i32,
        tile_z: i32,
        rotation: i32,
        texture: i32,
        shape: i32,
        overlay_sw: i32,
        underlay_sw: i32,
        overlay_se: i32,
        underlay_se: i32,
        overlay_nw: i32,
        underlay_nw: i32,
        overlay_ne: i32,
        underlay_ne: i32,
        overlay_rgb: i32,
        underlay_rgb: i32,
    ) -> Self {
        let flat = !(height_sw != height_se || height_sw != height_ne || height_sw != height_nw);
        let half_tile = TILE_WIDTH / 2;
        let quarter_tile = TILE_WIDTH / 4;
        let three_quarter_tile = (TILE_WIDTH * 3) / 4;
        let mesh = SHAPED_TILE_POINT_DATA[shape as usize];
        let mesh_length = mesh.len();
        let mut vertex_x = vec![0; mesh_length];
        let mut vertex_y = vec![0; mesh_length];
        let mut vertex_z = vec![0; mesh_length];
        let mut vertex_colour_overlay = vec![0; mesh_length];
        let mut vertex_colour_underlay = vec![0; mesh_length];
        let tile_pos_x = tile_x * TILE_WIDTH;
        let tile_pos_y = tile_z * TILE_WIDTH;

        for vertex in 0..mesh_length {
            let mut vertex_type = mesh[vertex];
            if vertex_type & 1 == 0 && vertex_type <= 8 {
                vertex_type = ((vertex_type - rotation - rotation - 1) & 7) + 1;
            }
            if vertex_type > 8 && vertex_type <= 12 {
                vertex_type = ((vertex_type - 9 - rotation) & 3) + 9;
            }
            if vertex_type > 12 && vertex_type <= 16 {
                vertex_type = ((vertex_type - 13 - rotation) & 3) + 13;
            }
            let (vx, vz, vy, overlay, underlay) = match vertex_type {
                1 => (tile_pos_x, tile_pos_y, height_sw, overlay_sw, underlay_sw),
                2 => (
                    tile_pos_x + half_tile,
                    tile_pos_y,
                    (height_sw + height_se) >> 1,
                    (overlay_sw + overlay_se) >> 1,
                    (underlay_sw + underlay_se) >> 1,
                ),
                3 => (
                    tile_pos_x + TILE_WIDTH,
                    tile_pos_y,
                    height_se,
                    overlay_se,
                    underlay_se,
                ),
                4 => (
                    tile_pos_x + TILE_WIDTH,
                    tile_pos_y + half_tile,
                    (height_se + height_ne) >> 1,
                    (overlay_se + overlay_ne) >> 1,
                    (underlay_se + underlay_ne) >> 1,
                ),
                5 => (
                    tile_pos_x + TILE_WIDTH,
                    tile_pos_y + TILE_WIDTH,
                    height_ne,
                    overlay_ne,
                    underlay_ne,
                ),
                6 => (
                    tile_pos_x + half_tile,
                    tile_pos_y + TILE_WIDTH,
                    (height_ne + height_nw) >> 1,
                    (overlay_ne + overlay_nw) >> 1,
                    (underlay_ne + underlay_nw) >> 1,
                ),
                7 => (
                    tile_pos_x,
                    tile_pos_y + TILE_WIDTH,
                    height_nw,
                    overlay_nw,
                    underlay_nw,
                ),
                8 => (
                    tile_pos_x,
                    tile_pos_y + half_tile,
                    (height_nw + height_sw) >> 1,
                    (overlay_nw + overlay_sw) >> 1,
                    (underlay_nw + underlay_sw) >> 1,
                ),
                9 => (
                    tile_pos_x + half_tile,
                    tile_pos_y + quarter_tile,
                    (height_sw + height_se) >> 1,
                    (overlay_sw + overlay_se) >> 1,
                    (underlay_sw + underlay_se) >> 1,
                ),
                10 => (
                    tile_pos_x + three_quarter_tile,
                    tile_pos_y + half_tile,
                    (height_se + height_ne) >> 1,
                    (overlay_se + overlay_ne) >> 1,
                    (underlay_se + underlay_ne) >> 1,
                ),
                11 => (
                    tile_pos_x + half_tile,
                    tile_pos_y + three_quarter_tile,
                    (height_ne + height_nw) >> 1,
                    (overlay_ne + overlay_nw) >> 1,
                    (underlay_ne + underlay_nw) >> 1,
                ),
                12 => (
                    tile_pos_x + quarter_tile,
                    tile_pos_y + half_tile,
                    (height_nw + height_sw) >> 1,
                    (overlay_nw + overlay_sw) >> 1,
                    (underlay_nw + underlay_sw) >> 1,
                ),
                13 => (
                    tile_pos_x + quarter_tile,
                    tile_pos_y + quarter_tile,
                    height_sw,
                    overlay_sw,
                    underlay_sw,
                ),
                14 => (
                    tile_pos_x + three_quarter_tile,
                    tile_pos_y + quarter_tile,
                    height_se,
                    overlay_se,
                    underlay_se,
                ),
                15 => (
                    tile_pos_x + three_quarter_tile,
                    tile_pos_y + three_quarter_tile,
                    height_ne,
                    overlay_ne,
                    underlay_ne,
                ),
                _ => (
                    tile_pos_x + quarter_tile,
                    tile_pos_y + three_quarter_tile,
                    height_nw,
                    overlay_nw,
                    underlay_nw,
                ),
            };
            vertex_x[vertex] = vx;
            vertex_y[vertex] = vy;
            vertex_z[vertex] = vz;
            vertex_colour_overlay[vertex] = overlay;
            vertex_colour_underlay[vertex] = underlay;
        }

        let elements = SHAPED_TILE_ELEMENT_DATA[shape as usize];
        let vertex_count = elements.len() / 4;
        let mut triangle_a = vec![0; vertex_count];
        let mut triangle_b = vec![0; vertex_count];
        let mut triangle_c = vec![0; vertex_count];
        let mut triangle_hsl_a = vec![0; vertex_count];
        let mut triangle_hsl_b = vec![0; vertex_count];
        let mut triangle_hsl_c = vec![0; vertex_count];
        let mut triangle_texture = (texture != -1).then(|| vec![0; vertex_count]);

        for vertex in 0..vertex_count {
            let offset = vertex * 4;
            let overlay_or_underlay = elements[offset];
            let mut idx_a = elements[offset + 1];
            let mut idx_b = elements[offset + 2];
            let mut idx_c = elements[offset + 3];
            if idx_a < 4 {
                idx_a = (idx_a - rotation) & 3;
            }
            if idx_b < 4 {
                idx_b = (idx_b - rotation) & 3;
            }
            if idx_c < 4 {
                idx_c = (idx_c - rotation) & 3;
            }
            triangle_a[vertex] = idx_a;
            triangle_b[vertex] = idx_b;
            triangle_c[vertex] = idx_c;
            if overlay_or_underlay == 0 {
                triangle_hsl_a[vertex] = vertex_colour_overlay[idx_a as usize];
                triangle_hsl_b[vertex] = vertex_colour_overlay[idx_b as usize];
                triangle_hsl_c[vertex] = vertex_colour_overlay[idx_c as usize];
                if let Some(triangle_texture) = &mut triangle_texture {
                    triangle_texture[vertex] = -1;
                }
            } else {
                triangle_hsl_a[vertex] = vertex_colour_underlay[idx_a as usize];
                triangle_hsl_b[vertex] = vertex_colour_underlay[idx_b as usize];
                triangle_hsl_c[vertex] = vertex_colour_underlay[idx_c as usize];
                if let Some(triangle_texture) = &mut triangle_texture {
                    triangle_texture[vertex] = texture;
                }
            }
        }

        ShapedTile {
            vertex_x,
            vertex_y,
            vertex_z,
            triangle_hsl_a,
            triangle_hsl_b,
            triangle_hsl_c,
            triangle_a,
            triangle_b,
            triangle_c,
            triangle_texture,
            flat,
            shape,
            rotation,
            underlay_rgb,
            overlay_rgb,
        }
    }
}

// Port of scene::tile::Tile.java - one map square's full render state (which flavor of
// floor/wall/decoration/ground-item occupies it, plus up to 5 interactive objects). The
// polymorphic Animable/Linkable base and the interactive-object slots are placeholders for the
// same reason as scene_object.rs's own renderable fields - nothing populates a real scene graph
// yet (WorldController/Region are out of scope, see AGENTS.md).
#[derive(Clone)]
pub struct Tile {
    pub z: i32,
    pub x: i32,
    pub y: i32,
    // Java's anInt1310 - the plane this Tile was originally created at, set once in the
    // constructor and never touched again, unlike `z` (which applyBridgeMode mutates in place
    // when a tile moves down a plane). Needed because vertexHeights/renderTile's terrain
    // dispatch are always indexed by the ORIGINAL plane, not wherever the Tile currently lives
    // in tileArray.
    pub logic_plane: i32,
    pub plain_tile: Option<PlainTile>,
    pub shaped_tile: Option<ShapedTile>,
    pub wall: Option<Wall>,
    pub wall_decoration: Option<WallDecoration>,
    pub ground_decoration: Option<GroundDecoration>,
    pub ground_item_tile: Option<GroundItemTile>,
    pub entity_count: i32,
    pub interactive_objects: [Option<SharedEntity>; 5],
    pub interactive_objects_size: [i32; 5],
    pub interactive_objects_size_or: i32,
    pub logic_height: i32,
    pub draw: bool,
    pub visible: bool,
    pub draw_entities: bool,
    pub wall_cull_direction: i32,
    pub an_int_1326: i32,
    pub an_int_1327: i32,
    pub an_int_1328: i32,
    pub tile_below: Option<Box<Tile>>,
}

impl Tile {
    pub fn new(z: i32, x: i32, y: i32) -> Self {
        Tile {
            z,
            x,
            y,
            logic_plane: z,
            plain_tile: None,
            shaped_tile: None,
            wall: None,
            wall_decoration: None,
            ground_decoration: None,
            ground_item_tile: None,
            entity_count: 0,
            interactive_objects: [None, None, None, None, None],
            interactive_objects_size: [0; 5],
            interactive_objects_size_or: 0,
            logic_height: 0,
            draw: false,
            visible: false,
            draw_entities: false,
            wall_cull_direction: 0,
            an_int_1326: 0,
            an_int_1327: 0,
            an_int_1328: 0,
            tile_below: None,
        }
    }
}

// Port of TiledUtils.java - pure rotation math for remapping an object's/map-chunk's position
// within an 8x8 landscape chunk under one of the 4 cardinal map rotations.
pub fn get_rotated_landscape_chunk_x(
    rotation: i32,
    object_size_y: i32,
    x: i32,
    y: i32,
    object_size_x: i32,
) -> i32 {
    match rotation & 3 {
        0 => x,
        1 => y,
        2 => 7 - x - (object_size_x - 1),
        _ => 7 - y - (object_size_y - 1),
    }
}

pub fn get_rotated_landscape_chunk_y(
    y: i32,
    object_size_y: i32,
    rotation: i32,
    object_size_x: i32,
    x: i32,
) -> i32 {
    match rotation & 3 {
        0 => y,
        1 => 7 - x - (object_size_x - 1),
        2 => 7 - y - (object_size_y - 1),
        _ => x,
    }
}

pub fn get_rotated_map_chunk_x(rotation: i32, y: i32, x: i32) -> i32 {
    match rotation & 3 {
        0 => x,
        1 => y,
        2 => 7 - x,
        _ => 7 - y,
    }
}

pub fn get_rotated_map_chunk_y(y: i32, rotation: i32, x: i32) -> i32 {
    match rotation & 3 {
        0 => y,
        1 => 7 - x,
        2 => 7 - y,
        _ => x,
    }
}
