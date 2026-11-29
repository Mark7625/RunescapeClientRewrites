use std::cell::RefCell;
use std::rc::Rc;

use crate::scene_object::{
    GroundDecoration, GroundItemTile, InteractiveObject, Wall, WallDecoration,
};

pub type SharedEntity = Rc<RefCell<InteractiveObject>>;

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

// Rust-only, for ground blending. Which of the tile's four corners - as bits in sw, se, ne, nw
// order - the shape's underlay and overlay triangles actually reach.
//
// A shaped tile is the case that makes blending at whole-tile granularity wrong: the overlay of
// a tile split down the middle only covers the corners on its own side of the split, so those
// are the only corners it has any business colouring. The rest of the tile is ground, and the
// vertices in between the corners aren't shared with anything - ShapedTile interpolates them
// from the corner colours either side.
pub fn shape_corner_coverage(shape: i32, rotation: i32) -> (u8, u8) {
    let mesh = SHAPED_TILE_POINT_DATA[shape as usize];
    let elements = SHAPED_TILE_ELEMENT_DATA[shape as usize];
    let mut underlay = 0u8;
    let mut overlay = 0u8;
    for triangle in elements.chunks(4) {
        let mask = if triangle[0] == 0 {
            &mut underlay
        } else {
            &mut overlay
        };
        for &element in &triangle[1..] {
            // Both halves of the rotation ShapedTile::new applies: the first four mesh slots are
            // the corners and rotate through the triangle's own indices, and a mesh slot's point
            // type rotates too - though only the even ones, which are never a corner.
            let index = if element < 4 {
                (element - rotation) & 3
            } else {
                element
            };
            let mut vertex_type = mesh[index as usize];
            if vertex_type & 1 == 0 && vertex_type <= 8 {
                vertex_type = ((vertex_type - rotation - rotation - 1) & 7) + 1;
            }
            match vertex_type {
                1 => *mask |= 1,
                3 => *mask |= 2,
                5 => *mask |= 4,
                7 => *mask |= 8,
                _ => {}
            }
        }
    }
    (underlay, overlay)
}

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

#[derive(Clone)]
pub struct Tile {
    pub z: i32,
    pub x: i32,
    pub y: i32,
    pub logic_plane: i32,
    pub plain_tile: Option<PlainTile>,
    pub shaped_tile: Option<std::rc::Rc<ShapedTile>>,
    pub wall: Option<Box<Wall>>,
    pub wall_decoration: Option<Box<WallDecoration>>,
    pub ground_decoration: Option<Box<GroundDecoration>>,
    pub ground_item_tile: Option<Box<GroundItemTile>>,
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


#[cfg(test)]
mod shape_coverage_test {
    use super::*;

    const SW: u8 = 1;
    const SE: u8 = 2;
    const NE: u8 = 4;
    const NW: u8 = 8;

    #[test]
    fn a_plain_shape_is_all_ground_and_a_full_overlay_is_all_overlay() {
        for rotation in 0..4 {
            assert_eq!(shape_corner_coverage(0, rotation), (SW | SE | NE | NW, 0));
            assert_eq!(shape_corner_coverage(1, rotation), (0, SW | SE | NE | NW));
        }
    }

    #[test]
    fn a_split_shape_gives_each_half_only_the_corners_on_its_own_side() {
        // Shape 2 is the diagonal split: the overlay takes the south-west half, so it reaches
        // every corner but the north-east one, and the ground takes the other three. The two
        // meet along the corners they share, which is the diagonal itself.
        assert_eq!(shape_corner_coverage(2, 0), (SE | NE | NW, SW | SE | NW));
        // Each turn swaps which way the split runs, so the pair swaps with it.
        assert_eq!(shape_corner_coverage(2, 1), (SW | SE | NE, SW | NE | NW));
        assert_eq!(shape_corner_coverage(2, 2), (SW | SE | NW, SE | NE | NW));
        assert_eq!(shape_corner_coverage(2, 3), (SW | NE | NW, SW | SE | NE));
    }

    #[test]
    fn every_shape_covers_every_corner_with_one_half_or_the_other() {
        for shape in 0..SHAPED_TILE_POINT_DATA.len() as i32 {
            for rotation in 0..4 {
                let (underlay, overlay) = shape_corner_coverage(shape, rotation);
                assert_eq!(
                    underlay | overlay,
                    SW | SE | NE | NW,
                    "shape {shape} rotation {rotation} leaves a corner uncovered"
                );
            }
        }
    }
}
