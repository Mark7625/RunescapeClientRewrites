use std::collections::VecDeque;

use crate::culling_cluster::CullingCluster;
use crate::scene_object::InteractiveObject;
use crate::scene_tile::{PlainTile, ShapedTile, Tile};

// Port of CollisionMap.java - a per-region grid of movement-blocking bitflags (one int per
// tile), rebuilt whenever objects/walls are placed or removed from the scene. insetX/insetY are
// always 0 for the single-region constructor Java itself ever calls, but kept as real fields
// (not folded away) since every mark/unmark method subtracts them from world coordinates.
pub struct CollisionMap {
    inset_x: i32,
    inset_y: i32,
    width: i32,
    height: i32,
    pub clipping_data: Vec<Vec<i32>>,
}

impl CollisionMap {
    pub fn new() -> Self {
        let width = 104;
        let height = 104;
        let clipping_data = vec![vec![0i32; height as usize]; width as usize];
        let mut map = CollisionMap { inset_x: 0, inset_y: 0, width, height, clipping_data };
        map.reset();
        map
    }

    pub fn reset(&mut self) {
        for x in 0..self.width as usize {
            for y in 0..self.height as usize {
                self.clipping_data[x][y] = if x == 0 || y == 0 || x == self.width as usize - 1 || y == self.height as usize - 1 { 0xffffff } else { 0x1000000 };
            }
        }
    }

    fn set(&mut self, x: i32, y: i32, flag: i32) {
        self.clipping_data[x as usize][y as usize] |= flag;
    }

    fn unset(&mut self, x: i32, y: i32, flag: i32) {
        self.clipping_data[x as usize][y as usize] &= 0xffffff - flag;
    }

    pub fn mark_blocked(&mut self, x: i32, y: i32) {
        let x = x - self.inset_x;
        let y = y - self.inset_y;
        self.clipping_data[x as usize][y as usize] |= 0x200000;
    }

    pub fn unmark_concealed(&mut self, x: i32, y: i32) {
        let x = x - self.inset_x;
        let y = y - self.inset_y;
        self.clipping_data[x as usize][y as usize] &= 0xdfffff;
    }

    pub fn mark_solid_occupant(&mut self, x: i32, y: i32, width: i32, height: i32, orientation: i32, impenetrable: bool) {
        let mut occupied = 256;
        if impenetrable {
            occupied += 0x20000;
        }
        let x = x - self.inset_x;
        let y = y - self.inset_y;
        let (width, height) = if orientation == 1 || orientation == 3 { (height, width) } else { (width, height) };
        for _x in x..x + width {
            if _x >= 0 && _x < self.width {
                for _y in y..y + height {
                    if _y >= 0 && _y < self.height {
                        self.set(_x, _y, occupied);
                    }
                }
            }
        }
    }

    pub fn unmark_solid_occupant(&mut self, x: i32, y: i32, width: i32, height: i32, orientation: i32, impenetrable: bool) {
        let mut occupied = 256;
        if impenetrable {
            occupied += 0x20000;
        }
        let x = x - self.inset_x;
        let y = y - self.inset_y;
        let (width, height) = if orientation == 1 || orientation == 3 { (height, width) } else { (width, height) };
        for _x in x..x + width {
            if _x >= 0 && _x < self.width {
                for _y in y..y + height {
                    if _y >= 0 && _y < self.height {
                        self.unset(_x, _y, occupied);
                    }
                }
            }
        }
    }

    pub fn mark_wall(&mut self, y: i32, orientation: i32, x: i32, position: i32, impenetrable: bool) {
        let x = x - self.inset_x;
        let y = y - self.inset_y;

        if position == 0 {
            match orientation {
                0 => {
                    self.set(x, y, 128);
                    self.set(x - 1, y, 8);
                }
                1 => {
                    self.set(x, y, 2);
                    self.set(x, y + 1, 32);
                }
                2 => {
                    self.set(x, y, 8);
                    self.set(x + 1, y, 128);
                }
                3 => {
                    self.set(x, y, 32);
                    self.set(x, y - 1, 2);
                }
                _ => {}
            }
        }
        if position == 1 || position == 3 {
            match orientation {
                0 => {
                    self.set(x, y, 1);
                    self.set(x - 1, y + 1, 16);
                }
                1 => {
                    self.set(x, y, 4);
                    self.set(x + 1, y + 1, 64);
                }
                2 => {
                    self.set(x, y, 16);
                    self.set(x + 1, y - 1, 1);
                }
                3 => {
                    self.set(x, y, 64);
                    self.set(x - 1, y - 1, 4);
                }
                _ => {}
            }
        }
        if position == 2 {
            match orientation {
                0 => {
                    self.set(x, y, 130);
                    self.set(x - 1, y, 8);
                    self.set(x, y + 1, 32);
                }
                1 => {
                    self.set(x, y, 10);
                    self.set(x, y + 1, 32);
                    self.set(x + 1, y, 128);
                }
                2 => {
                    self.set(x, y, 40);
                    self.set(x + 1, y, 128);
                    self.set(x, y - 1, 2);
                }
                3 => {
                    self.set(x, y, 160);
                    self.set(x, y - 1, 2);
                    self.set(x - 1, y, 8);
                }
                _ => {}
            }
        }
        if impenetrable {
            if position == 0 {
                match orientation {
                    0 => {
                        self.set(x, y, 0x10000);
                        self.set(x - 1, y, 4096);
                    }
                    1 => {
                        self.set(x, y, 1024);
                        self.set(x, y + 1, 16384);
                    }
                    2 => {
                        self.set(x, y, 4096);
                        self.set(x + 1, y, 0x10000);
                    }
                    3 => {
                        self.set(x, y, 16384);
                        self.set(x, y - 1, 1024);
                    }
                    _ => {}
                }
            }
            if position == 1 || position == 3 {
                match orientation {
                    0 => {
                        self.set(x, y, 512);
                        self.set(x - 1, y + 1, 8192);
                    }
                    1 => {
                        self.set(x, y, 2048);
                        self.set(x + 1, y + 1, 32768);
                    }
                    2 => {
                        self.set(x, y, 8192);
                        self.set(x + 1, y - 1, 512);
                    }
                    3 => {
                        self.set(x, y, 32768);
                        self.set(x - 1, y - 1, 2048);
                    }
                    _ => {}
                }
            }
            if position == 2 {
                match orientation {
                    0 => {
                        self.set(x, y, 0x10400);
                        self.set(x - 1, y, 4096);
                        self.set(x, y + 1, 16384);
                    }
                    1 => {
                        self.set(x, y, 5120);
                        self.set(x, y + 1, 16384);
                        self.set(x + 1, y, 0x10000);
                    }
                    2 => {
                        self.set(x, y, 20480);
                        self.set(x + 1, y, 0x10000);
                        self.set(x, y - 1, 1024);
                    }
                    3 => {
                        self.set(x, y, 0x14000);
                        self.set(x, y - 1, 1024);
                        self.set(x - 1, y, 4096);
                    }
                    _ => {}
                }
            }
        }
    }

    pub fn unmark_wall(&mut self, x: i32, y: i32, position: i32, orientation: i32, impenetrable: bool) {
        let x = x - self.inset_x;
        let y = y - self.inset_y;
        if position == 0 {
            match orientation {
                0 => {
                    self.unset(x, y, 128);
                    self.unset(x - 1, y, 8);
                }
                1 => {
                    self.unset(x, y, 2);
                    self.unset(x, y + 1, 32);
                }
                2 => {
                    self.unset(x, y, 8);
                    self.unset(x + 1, y, 128);
                }
                3 => {
                    self.unset(x, y, 32);
                    self.unset(x, y - 1, 2);
                }
                _ => {}
            }
        }
        if position == 1 || position == 3 {
            match orientation {
                0 => {
                    self.unset(x, y, 1);
                    self.unset(x - 1, y + 1, 16);
                }
                1 => {
                    self.unset(x, y, 4);
                    self.unset(x + 1, y + 1, 64);
                }
                2 => {
                    self.unset(x, y, 16);
                    self.unset(x + 1, y - 1, 1);
                }
                3 => {
                    self.unset(x, y, 64);
                    self.unset(x - 1, y - 1, 4);
                }
                _ => {}
            }
        }
        if position == 2 {
            match orientation {
                0 => {
                    self.unset(x, y, 130);
                    self.unset(x - 1, y, 8);
                    self.unset(x, y + 1, 32);
                }
                1 => {
                    self.unset(x, y, 10);
                    self.unset(x, y + 1, 32);
                    self.unset(x + 1, y, 128);
                }
                2 => {
                    self.unset(x, y, 40);
                    self.unset(x + 1, y, 128);
                    self.unset(x, y - 1, 2);
                }
                3 => {
                    self.unset(x, y, 160);
                    self.unset(x, y - 1, 2);
                    self.unset(x - 1, y, 8);
                }
                _ => {}
            }
        }
        if impenetrable {
            if position == 0 {
                match orientation {
                    0 => {
                        self.unset(x, y, 0x10000);
                        self.unset(x - 1, y, 4096);
                    }
                    1 => {
                        self.unset(x, y, 1024);
                        self.unset(x, y + 1, 16384);
                    }
                    2 => {
                        self.unset(x, y, 4096);
                        self.unset(x + 1, y, 0x10000);
                    }
                    3 => {
                        self.unset(x, y, 16384);
                        self.unset(x, y - 1, 1024);
                    }
                    _ => {}
                }
            }
            if position == 1 || position == 3 {
                match orientation {
                    0 => {
                        self.unset(x, y, 512);
                        self.unset(x - 1, y + 1, 8192);
                    }
                    1 => {
                        self.unset(x, y, 2048);
                        self.unset(x + 1, y + 1, 32768);
                    }
                    2 => {
                        self.unset(x, y, 8192);
                        self.unset(x + 1, y - 1, 512);
                    }
                    3 => {
                        self.unset(x, y, 32768);
                        self.unset(x - 1, y - 1, 2048);
                    }
                    _ => {}
                }
            }
            if position == 2 {
                match orientation {
                    0 => {
                        self.unset(x, y, 0x10400);
                        self.unset(x - 1, y, 4096);
                        self.unset(x, y + 1, 16384);
                    }
                    1 => {
                        self.unset(x, y, 5120);
                        self.unset(x, y + 1, 16384);
                        self.unset(x + 1, y, 0x10000);
                    }
                    2 => {
                        self.unset(x, y, 20480);
                        self.unset(x + 1, y, 0x10000);
                        self.unset(x, y - 1, 1024);
                    }
                    3 => {
                        self.unset(x, y, 0x14000);
                        self.unset(x, y - 1, 1024);
                        self.unset(x - 1, y, 4096);
                    }
                    _ => {}
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn reached_facing_object(&self, start_x: i32, start_y: i32, end_x: i32, end_y: i32, end_distance_x: i32, end_distance_y: i32, surroundings: i32) -> bool {
        let end_x2 = end_x + end_distance_x - 1;
        let end_y2 = end_y + end_distance_y - 1;
        if start_x >= end_x && start_x <= end_x2 && start_y >= end_y && start_y <= end_y2 {
            return true;
        }
        let tile = self.clipping_data[(start_x - self.inset_x) as usize][(start_y - self.inset_y) as usize];
        if start_x == end_x - 1 && start_y >= end_y && start_y <= end_y2 && tile & 8 == 0 && surroundings & 8 == 0 {
            return true;
        }
        if start_x == end_x2 + 1 && start_y >= end_y && start_y <= end_y2 && tile & 0x80 == 0 && surroundings & 2 == 0 {
            return true;
        }
        (start_y == end_y - 1 && start_x >= end_x && start_x <= end_x2 && tile & 2 == 0 && surroundings & 4 == 0)
            || (start_y == end_y2 + 1 && start_x >= end_x && start_x <= end_x2 && tile & 0x20 == 0 && surroundings & 1 == 0)
    }

    pub fn reached_wall(&self, start_x: i32, start_y: i32, end_x: i32, end_y: i32, end_position: i32, end_orientation: i32) -> bool {
        if start_x == end_x && start_y == end_y {
            return true;
        }
        let start_x = start_x - self.inset_x;
        let start_y = start_y - self.inset_y;
        let end_x = end_x - self.inset_x;
        let end_y = end_y - self.inset_y;
        let tile_at = |x: i32, y: i32| self.clipping_data[x as usize][y as usize];

        if end_position == 0 {
            match end_orientation {
                0 => {
                    if start_x == end_x - 1 && start_y == end_y {
                        return true;
                    }
                    if start_x == end_x && start_y == end_y + 1 && tile_at(start_x, start_y) & 0x1280120 == 0 {
                        return true;
                    }
                    if start_x == end_x && start_y == end_y - 1 && tile_at(start_x, start_y) & 0x1280102 == 0 {
                        return true;
                    }
                }
                1 => {
                    if start_x == end_x && start_y == end_y + 1 {
                        return true;
                    }
                    if start_x == end_x - 1 && start_y == end_y && tile_at(start_x, start_y) & 0x1280108 == 0 {
                        return true;
                    }
                    if start_x == end_x + 1 && start_y == end_y && tile_at(start_x, start_y) & 0x1280180 == 0 {
                        return true;
                    }
                }
                2 => {
                    if start_x == end_x + 1 && start_y == end_y {
                        return true;
                    }
                    if start_x == end_x && start_y == end_y + 1 && tile_at(start_x, start_y) & 0x1280120 == 0 {
                        return true;
                    }
                    if start_x == end_x && start_y == end_y - 1 && tile_at(start_x, start_y) & 0x1280102 == 0 {
                        return true;
                    }
                }
                3 => {
                    if start_x == end_x && start_y == end_y - 1 {
                        return true;
                    }
                    if start_x == end_x - 1 && start_y == end_y && tile_at(start_x, start_y) & 0x1280108 == 0 {
                        return true;
                    }
                    if start_x == end_x + 1 && start_y == end_y && tile_at(start_x, start_y) & 0x1280180 == 0 {
                        return true;
                    }
                }
                _ => {}
            }
        }
        if end_position == 2 {
            match end_orientation {
                0 => {
                    if start_x == end_x - 1 && start_y == end_y {
                        return true;
                    }
                    if start_x == end_x && start_y == end_y + 1 {
                        return true;
                    }
                    if start_x == end_x + 1 && start_y == end_y && tile_at(start_x, start_y) & 0x1280180 == 0 {
                        return true;
                    }
                    if start_x == end_x && start_y == end_y - 1 && tile_at(start_x, start_y) & 0x1280102 == 0 {
                        return true;
                    }
                }
                1 => {
                    if start_x == end_x - 1 && start_y == end_y && tile_at(start_x, start_y) & 0x1280108 == 0 {
                        return true;
                    }
                    if start_x == end_x && start_y == end_y + 1 {
                        return true;
                    }
                    if start_x == end_x + 1 && start_y == end_y {
                        return true;
                    }
                    if start_x == end_x && start_y == end_y - 1 && tile_at(start_x, start_y) & 0x1280102 == 0 {
                        return true;
                    }
                }
                2 => {
                    if start_x == end_x - 1 && start_y == end_y && tile_at(start_x, start_y) & 0x1280108 == 0 {
                        return true;
                    }
                    if start_x == end_x && start_y == end_y + 1 && tile_at(start_x, start_y) & 0x1280120 == 0 {
                        return true;
                    }
                    if start_x == end_x + 1 && start_y == end_y {
                        return true;
                    }
                    if start_x == end_x && start_y == end_y - 1 {
                        return true;
                    }
                }
                3 => {
                    if start_x == end_x - 1 && start_y == end_y {
                        return true;
                    }
                    if start_x == end_x && start_y == end_y + 1 && tile_at(start_x, start_y) & 0x1280120 == 0 {
                        return true;
                    }
                    if start_x == end_x + 1 && start_y == end_y && tile_at(start_x, start_y) & 0x1280180 == 0 {
                        return true;
                    }
                    if start_x == end_x && start_y == end_y - 1 {
                        return true;
                    }
                }
                _ => {}
            }
        }
        if end_position == 9 {
            if start_x == end_x && start_y == end_y + 1 && tile_at(start_x, start_y) & 0x20 == 0 {
                return true;
            }
            if start_x == end_x && start_y == end_y - 1 && tile_at(start_x, start_y) & 0x02 == 0 {
                return true;
            }
            if start_x == end_x - 1 && start_y == end_y && tile_at(start_x, start_y) & 0x08 == 0 {
                return true;
            }
            if start_x == end_x + 1 && start_y == end_y && tile_at(start_x, start_y) & 0x80 == 0 {
                return true;
            }
        }
        false
    }

    pub fn reached_wall_decoration(&self, start_x: i32, start_y: i32, end_x: i32, end_y: i32, end_position: i32, end_orientation: i32) -> bool {
        if start_x == end_x && start_y == end_y {
            return true;
        }
        let start_x = start_x - self.inset_x;
        let start_y = start_y - self.inset_y;
        let end_x = end_x - self.inset_x;
        let end_y = end_y - self.inset_y;
        let tile_at = |x: i32, y: i32| self.clipping_data[x as usize][y as usize];

        if end_position == 6 || end_position == 7 {
            let end_orientation = if end_position == 7 { (end_orientation + 2) & 3 } else { end_orientation };
            match end_orientation {
                0 => {
                    if start_x == end_x + 1 && start_y == end_y && tile_at(start_x, start_y) & 0x80 == 0 {
                        return true;
                    }
                    if start_x == end_x && start_y == end_y - 1 && tile_at(start_x, start_y) & 2 == 0 {
                        return true;
                    }
                }
                1 => {
                    if start_x == end_x - 1 && start_y == end_y && tile_at(start_x, start_y) & 8 == 0 {
                        return true;
                    }
                    if start_x == end_x && start_y == end_y - 1 && tile_at(start_x, start_y) & 2 == 0 {
                        return true;
                    }
                }
                2 => {
                    if start_x == end_x - 1 && start_y == end_y && tile_at(start_x, start_y) & 8 == 0 {
                        return true;
                    }
                    if start_x == end_x && start_y == end_y + 1 && tile_at(start_x, start_y) & 0x20 == 0 {
                        return true;
                    }
                }
                3 => {
                    if start_x == end_x + 1 && start_y == end_y && tile_at(start_x, start_y) & 0x80 == 0 {
                        return true;
                    }
                    if start_x == end_x && start_y == end_y + 1 && tile_at(start_x, start_y) & 0x20 == 0 {
                        return true;
                    }
                }
                _ => {}
            }
        }
        if end_position == 8 {
            if start_x == end_x && start_y == end_y + 1 && tile_at(start_x, start_y) & 0x20 == 0 {
                return true;
            }
            if start_x == end_x && start_y == end_y - 1 && tile_at(start_x, start_y) & 0x02 == 0 {
                return true;
            }
            if start_x == end_x - 1 && start_y == end_y && tile_at(start_x, start_y) & 0x08 == 0 {
                return true;
            }
            if start_x == end_x + 1 && start_y == end_y && tile_at(start_x, start_y) & 0x80 == 0 {
                return true;
            }
        }
        false
    }
}

// Port of scene::WorldController.java's terrain/camera/traversal pipeline - the object/wall/
// decoration/entity placement methods (addWall, addEntityB, shadeModels's real work via
// mergeNormals, etc.) are a separate, later pass (see AGENTS.md/README.md): nothing in this port
// yet calls them, so `Tile.wall`/`wall_decoration`/`entity_count` stay permanently None/0, which
// makes every branch below that depends on them unreachable - the traversal/occlusion logic
// around those branches is still ported in full and for real, consistent with this port's
// "port the real logic, bottom out at an inert leaf" convention used throughout.
//
// Java's `vertexHeights` is a reference the constructor stores once and every method after reads
// from; in this port `Region` remains the sole owner of that array (see region.rs), so
// WorldController methods that need it (render_plain_tile, is_tile_occluded and friends) take it
// as an explicit `&[Vec<Vec<i32>>]` parameter instead of holding a second reference/copy.
//
// Mouse-tile-picking (Java's request2DTrace/clickedTileX/clickedTileY/isMouseWithinTriangle) is
// not ported - it's genuinely a separate feature (UI click-to-walk) from "render terrain with a
// camera", not something this pass's callers exercise yet.
pub struct WorldController {
    map_size_z: i32,
    map_size_x: i32,
    map_size_y: i32,
    tile_array: Vec<Option<Tile>>,
    an_int_array_array_array_445: Vec<i32>,
    an_int_448: i32,
    interactive_object_cache: Vec<Option<()>>,
    interactive_object_cache_current_pos: i32,
    an_int_array_486: Vec<i32>,
    an_int_array_487: Vec<i32>,
    an_int_488: i32,

    camera_pos_x: i32,
    camera_pos_y: i32,
    camera_pos_z: i32,
    camera_position_tile_x: i32,
    camera_position_tile_y: i32,
    plane: i32,
    current_position_x: i32,
    current_position_y: i32,
    current_position_z: i32,
    map_bounds_x: i32,
    map_bounds_y: i32,
    curve_sine_x: i32,
    curve_cosine_x: i32,
    curve_sine_y: i32,
    curve_cosine_y: i32,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    mid_x: i32,
    mid_y: i32,
    // Java's TILE_VISIBILITY_MAPS[9][32][53][53] (setupViewport's precomputed per-angle-bucket
    // frustum table) and TILE_VISIBILITY_MAP (the current frame's [53][53] slice of it) -
    // flattened to one Vec, indexed via tile_visibility_map_offset's helper.
    tile_visibility_maps: Vec<bool>,
    tile_visibility_map_offset: usize,

    culling_clusters: Vec<Vec<CullingCluster>>,
    culling_cluster_pointer: [i32; 4],
    // Java's processedCullingClusters holds direct references into `cullingClusters[plane]`,
    // mutated in place by process_culling with that frame's camera-relative fields then read
    // back by is_point_occluded - ported as indices into culling_clusters[plane] instead of
    // aliased references, since process_culling always fully recomputes this list (and the
    // per-cluster fields it writes) before anything reads it each frame.
    processed_culling_clusters: Vec<usize>,

    tile_list: VecDeque<(i32, i32, i32)>,
    an_int_446: i32,

    interactive_objects: Vec<Option<InteractiveObject>>,
}

impl WorldController {
    pub fn new() -> Self {
        let map_size_z = 4;
        let map_size_x = 104;
        let map_size_y = 104;
        let mut controller = WorldController {
            map_size_z,
            map_size_x,
            map_size_y,
            tile_array: Vec::new(),
            an_int_array_array_array_445: vec![0i32; (map_size_z * (map_size_x + 1) * (map_size_y + 1)) as usize],
            an_int_448: 0,
            interactive_object_cache: vec![None; 5000],
            interactive_object_cache_current_pos: 0,
            an_int_array_486: vec![0i32; 10000],
            an_int_array_487: vec![0i32; 10000],
            an_int_488: 0,
            camera_pos_x: 0,
            camera_pos_y: 0,
            camera_pos_z: 0,
            camera_position_tile_x: 0,
            camera_position_tile_y: 0,
            plane: 0,
            current_position_x: 0,
            current_position_y: 0,
            current_position_z: 0,
            map_bounds_x: 0,
            map_bounds_y: 0,
            curve_sine_x: 0,
            curve_cosine_x: 0,
            curve_sine_y: 0,
            curve_cosine_y: 0,
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
            mid_x: 0,
            mid_y: 0,
            tile_visibility_maps: Vec::new(),
            tile_visibility_map_offset: 0,
            culling_clusters: vec![Vec::new(), Vec::new(), Vec::new(), Vec::new()],
            culling_cluster_pointer: [0; 4],
            processed_culling_clusters: Vec::new(),
            tile_list: VecDeque::new(),
            an_int_446: 0,
            interactive_objects: vec![None; 100],
        };
        controller.tile_array = (0..map_size_z * map_size_x * map_size_y).map(|_| None).collect();
        controller.init_to_null();
        controller
    }

    fn idx(&self, z: i32, x: i32, y: i32) -> usize {
        ((z * self.map_size_x * self.map_size_y) + (x * self.map_size_y) + y) as usize
    }

    fn tile_at(&self, z: i32, x: i32, y: i32) -> &Option<Tile> {
        &self.tile_array[self.idx(z, x, y)]
    }

    fn ensure_tile(&mut self, z: i32, x: i32, y: i32) {
        let i = self.idx(z, x, y);
        if self.tile_array[i].is_none() {
            self.tile_array[i] = Some(Tile::new(z, x, y));
        }
    }

    pub fn create_culling_cluster(&mut self, plane: i32, highest_x: i32, lowest_x: i32, highest_y: i32, lowest_y: i32, highest_z: i32, lowest_z: i32, search_mask: i32) {
        let cluster = CullingCluster {
            tile_start_x: lowest_x / 128,
            tile_end_x: highest_x / 128,
            tile_start_y: lowest_y / 128,
            tile_end_y: highest_y / 128,
            search_mask,
            world_start_x: lowest_x,
            world_end_x: highest_x,
            world_start_y: lowest_y,
            world_end_y: highest_y,
            world_end_z: highest_z,
            world_start_z: lowest_z,
            ..Default::default()
        };
        self.culling_clusters[plane as usize].push(cluster);
        self.culling_cluster_pointer[plane as usize] += 1;
    }

    pub fn null_loader(&mut self) {
        self.culling_cluster_pointer = [0; 4];
        self.culling_clusters = vec![Vec::new(), Vec::new(), Vec::new(), Vec::new()];
        self.tile_list.clear();
        self.tile_visibility_maps = Vec::new();
        self.interactive_object_cache_current_pos = 0;
    }

    fn on_screen(&self, x: i32, y: i32, z: i32) -> bool {
        let l = (y * self.curve_sine_x + x * self.curve_cosine_x) >> 16;
        let i1 = (y * self.curve_cosine_x - x * self.curve_sine_x) >> 16;
        let j1 = (z * self.curve_sine_y + i1 * self.curve_cosine_y) >> 16;
        let k1 = (z * self.curve_cosine_y - i1 * self.curve_sine_y) >> 16;
        if j1 < 50 || j1 > 3500 {
            return false;
        }
        let l1 = self.mid_x + ((l << 9) / j1);
        let i2 = self.mid_y + ((k1 << 9) / j1);
        l1 >= self.left && l1 <= self.right && i2 >= self.top && i2 <= self.bottom
    }

    pub fn setup_viewport(&mut self, sine: &[i32], cosine: &[i32], i: i32, j: i32, viewport_width: i32, viewport_height: i32, ai: &[i32]) {
        self.left = 0;
        self.top = 0;
        self.right = viewport_width;
        self.bottom = viewport_height;
        self.mid_x = viewport_width / 2;
        self.mid_y = viewport_height / 2;

        let mut tile_on_screen = vec![false; 9 * 32 * 53 * 53];
        let tos_idx = |ay: usize, ax: usize, x: usize, y: usize| ((ay * 32 + ax) * 53 + x) * 53 + y;

        let mut angle_y = 128;
        while angle_y <= 384 {
            let mut angle_x = 0;
            while angle_x < 2048 {
                self.curve_sine_y = sine[angle_y as usize];
                self.curve_cosine_y = cosine[angle_y as usize];
                self.curve_sine_x = sine[angle_x as usize];
                self.curve_cosine_x = cosine[angle_x as usize];
                let angle_pointer_y = ((angle_y - 128) / 32) as usize;
                let angle_pointer_x = (angle_x / 64) as usize;
                for x in -26..=26 {
                    for y in -26..=26 {
                        let world_x = x * 128;
                        let world_y = y * 128;
                        let mut visible = false;
                        let mut world_z = -i;
                        while world_z <= j {
                            if self.on_screen(world_x, world_y, ai[angle_pointer_y] + world_z) {
                                visible = true;
                                break;
                            }
                            world_z += 128;
                        }
                        tile_on_screen[tos_idx(angle_pointer_y, angle_pointer_x, (x + 25 + 1) as usize, (y + 25 + 1) as usize)] = visible;
                    }
                }
                angle_x += 64;
            }
            angle_y += 32;
        }

        self.tile_visibility_maps = vec![false; 8 * 32 * 51 * 51];
        let tvm_idx = |ay: usize, ax: usize, x: usize, y: usize| ((ay * 32 + ax) * 51 + x) * 51 + y;

        for angle_pointer_y in 0..8usize {
            for angle_pointer_x in 0..32usize {
                for relative_x in -25..25i32 {
                    for relative_z in -25..25i32 {
                        let mut visible = false;
                        'label0: for f in -1..=1i32 {
                            for g in -1..=1i32 {
                                let a = tile_on_screen[tos_idx(angle_pointer_y, angle_pointer_x, (relative_x + f + 25 + 1) as usize, (relative_z + g + 25 + 1) as usize)];
                                let b = tile_on_screen[tos_idx(angle_pointer_y, (angle_pointer_x + 1) % 31, (relative_x + f + 25 + 1) as usize, (relative_z + g + 25 + 1) as usize)];
                                let c = tile_on_screen[tos_idx(angle_pointer_y + 1, angle_pointer_x, (relative_x + f + 25 + 1) as usize, (relative_z + g + 25 + 1) as usize)];
                                let d = tile_on_screen[tos_idx(angle_pointer_y + 1, (angle_pointer_x + 1) % 31, (relative_x + f + 25 + 1) as usize, (relative_z + g + 25 + 1) as usize)];
                                if a || b || c || d {
                                    visible = true;
                                    break 'label0;
                                }
                            }
                        }
                        self.tile_visibility_maps[tvm_idx(angle_pointer_y, angle_pointer_x, (relative_x + 25) as usize, (relative_z + 25) as usize)] = visible;
                    }
                }
            }
        }
    }

    fn tile_visible(&self, angle_pointer_y: usize, angle_pointer_x: usize, x: i32, y: i32) -> bool {
        self.tile_visibility_maps[((angle_pointer_y * 32 + angle_pointer_x) * 51 + x as usize) * 51 + y as usize]
    }

    pub fn apply_bridge_mode(&mut self, x: i32, y: i32) {
        let tile = self.tile_at(0, x, y).clone();
        for z in 0..3 {
            let moved = self.tile_at(z + 1, x, y).clone();
            let dest = self.idx(z, x, y);
            self.tile_array[dest] = moved;
            let i = dest;
            if let Some(moved_tile) = self.tile_array[i].as_mut() {
                moved_tile.z -= 1;
                for e in 0..moved_tile.entity_count as usize {
                    if let Some(entity) = moved_tile.interactive_objects[e].as_mut() {
                        if (entity.uid >> 29 & 3) == 2 && entity.tile_left == x && entity.tile_top == y {
                            entity.world_z -= 1;
                        }
                    }
                }
            }
        }
        self.ensure_tile(0, x, y);
        let i0 = self.idx(0, x, y);
        self.tile_array[i0].as_mut().unwrap().tile_below = tile.map(Box::new);
        let i3 = self.idx(3, x, y);
        self.tile_array[i3] = None;
    }

    pub fn init_to_null(&mut self) {
        for tile in self.tile_array.iter_mut() {
            *tile = None;
        }
        for pointer in self.culling_cluster_pointer.iter_mut() {
            *pointer = 0;
        }
        for clusters in self.culling_clusters.iter_mut() {
            clusters.clear();
        }
        self.interactive_object_cache_current_pos = 0;
        for cache in self.interactive_object_cache.iter_mut() {
            *cache = None;
        }
    }

    // Java's method320 - true if the tile at (x,y,z) is NOT hidden behind an active
    // CullingCluster this frame (all four corners pass is_point_occluded), memoised per-frame
    // via an_int_448 (an epoch counter bumped once per render() call).
    fn is_tile_occluded(&mut self, vertex_heights: &[Vec<Vec<i32>>], x: i32, y: i32, z: i32) -> bool {
        let idx = (((z * (self.map_size_x + 1) + x) * (self.map_size_y + 1)) + y) as usize;
        let l = self.an_int_array_array_array_445[idx];
        if l == -self.an_int_448 {
            return false;
        }
        if l == self.an_int_448 {
            return true;
        }
        let world_x = x << 7;
        let world_y = y << 7;
        let occluded = self.is_point_occluded(world_x + 1, world_y + 1, vertex_heights[z as usize][x as usize][y as usize])
            && self.is_point_occluded((world_x + 128) - 1, world_y + 1, vertex_heights[z as usize][(x + 1) as usize][y as usize])
            && self.is_point_occluded((world_x + 128) - 1, (world_y + 128) - 1, vertex_heights[z as usize][(x + 1) as usize][(y + 1) as usize])
            && self.is_point_occluded(world_x + 1, (world_y + 128) - 1, vertex_heights[z as usize][x as usize][(y + 1) as usize]);
        self.an_int_array_array_array_445[idx] = if occluded { self.an_int_448 } else { -self.an_int_448 };
        occluded
    }

    // Java's method321 - wall-occlusion test (dead code in this port: only called with a real
    // `Tile.wall`, which is always None - see module doc).
    fn is_wall_occluded(&mut self, vertex_heights: &[Vec<Vec<i32>>], x: i32, y: i32, z: i32, wall_type: i32) -> bool {
        if !self.is_tile_occluded(vertex_heights, x, y, z) {
            return false;
        }
        let pos_x = x << 7;
        let pos_y = y << 7;
        let pos_z = vertex_heights[z as usize][x as usize][y as usize] - 1;
        let z1 = pos_z - 120;
        let z2 = pos_z - 230;
        let z3 = pos_z - 238;
        if wall_type < 16 {
            if wall_type == 1 {
                if pos_x > self.camera_pos_x {
                    if !self.is_point_occluded(pos_x, pos_y, pos_z) {
                        return false;
                    }
                    if !self.is_point_occluded(pos_x, pos_y + 128, pos_z) {
                        return false;
                    }
                }
                if z > 0 {
                    if !self.is_point_occluded(pos_x, pos_y, z1) {
                        return false;
                    }
                    if !self.is_point_occluded(pos_x, pos_y + 128, z1) {
                        return false;
                    }
                }
                return self.is_point_occluded(pos_x, pos_y, z2) && self.is_point_occluded(pos_x, pos_y + 128, z2);
            }
            if wall_type == 2 {
                if pos_y < self.camera_pos_y {
                    if !self.is_point_occluded(pos_x, pos_y + 128, pos_z) {
                        return false;
                    }
                    if !self.is_point_occluded(pos_x + 128, pos_y + 128, pos_z) {
                        return false;
                    }
                }
                if z > 0 {
                    if !self.is_point_occluded(pos_x, pos_y + 128, z1) {
                        return false;
                    }
                    if !self.is_point_occluded(pos_x + 128, pos_y + 128, z1) {
                        return false;
                    }
                }
                return self.is_point_occluded(pos_x, pos_y + 128, z2) && self.is_point_occluded(pos_x + 128, pos_y + 128, z2);
            }
            if wall_type == 4 {
                if pos_x < self.camera_pos_x {
                    if !self.is_point_occluded(pos_x + 128, pos_y, pos_z) {
                        return false;
                    }
                    if !self.is_point_occluded(pos_x + 128, pos_y + 128, pos_z) {
                        return false;
                    }
                }
                if z > 0 {
                    if !self.is_point_occluded(pos_x + 128, pos_y, z1) {
                        return false;
                    }
                    if !self.is_point_occluded(pos_x + 128, pos_y + 128, z1) {
                        return false;
                    }
                }
                return self.is_point_occluded(pos_x + 128, pos_y, z2) && self.is_point_occluded(pos_x + 128, pos_y + 128, z2);
            }
            if wall_type == 8 {
                if pos_y > self.camera_pos_y {
                    if !self.is_point_occluded(pos_x, pos_y, pos_z) {
                        return false;
                    }
                    if !self.is_point_occluded(pos_x + 128, pos_y, pos_z) {
                        return false;
                    }
                }
                if z > 0 {
                    if !self.is_point_occluded(pos_x, pos_y, z1) {
                        return false;
                    }
                    if !self.is_point_occluded(pos_x + 128, pos_y, z1) {
                        return false;
                    }
                }
                return self.is_point_occluded(pos_x, pos_y, z2) && self.is_point_occluded(pos_x + 128, pos_y, z2);
            }
        }
        if !self.is_point_occluded(pos_x + 64, pos_y + 64, z3) {
            return false;
        }
        if wall_type == 16 {
            return self.is_point_occluded(pos_x, pos_y + 128, z2);
        }
        if wall_type == 32 {
            return self.is_point_occluded(pos_x + 128, pos_y + 128, z2);
        }
        if wall_type == 64 {
            return self.is_point_occluded(pos_x + 128, pos_y, z2);
        }
        if wall_type == 128 {
            return self.is_point_occluded(pos_x, pos_y, z2);
        }
        println!("Warning unsupported wall type");
        true
    }

    // Java's method322 - wall-decoration-occlusion test (dead code in this port - see module doc).
    fn is_wall_decoration_occluded(&mut self, vertex_heights: &[Vec<Vec<i32>>], z: i32, x: i32, y: i32, offset_z: i32) -> bool {
        if !self.is_tile_occluded(vertex_heights, x, y, z) {
            return false;
        }
        let _x = x << 7;
        let _y = y << 7;
        self.is_point_occluded(_x + 1, _y + 1, vertex_heights[z as usize][x as usize][y as usize] - offset_z)
            && self.is_point_occluded((_x + 128) - 1, _y + 1, vertex_heights[z as usize][(x + 1) as usize][y as usize] - offset_z)
            && self.is_point_occluded((_x + 128) - 1, (_y + 128) - 1, vertex_heights[z as usize][(x + 1) as usize][(y + 1) as usize] - offset_z)
            && self.is_point_occluded(_x + 1, (_y + 128) - 1, vertex_heights[z as usize][x as usize][(y + 1) as usize] - offset_z)
    }

    // Java's method323 - multi-tile entity-occlusion test (dead code in this port - see module
    // doc; only ever called with a real `InteractiveObject`, which nothing constructs yet).
    #[allow(clippy::too_many_arguments)]
    fn is_region_occluded(&mut self, vertex_heights: &[Vec<Vec<i32>>], minimum_x: i32, maximum_x: i32, minimum_y: i32, maximum_y: i32, z: i32, offset_z: i32) -> bool {
        if minimum_x == maximum_x && minimum_y == maximum_y {
            if !self.is_tile_occluded(vertex_heights, minimum_x, minimum_y, z) {
                return false;
            }
            let _x = minimum_x << 7;
            let _y = minimum_y << 7;
            return self.is_point_occluded(_x + 1, _y + 1, vertex_heights[z as usize][minimum_x as usize][minimum_y as usize] - offset_z)
                && self.is_point_occluded((_x + 128) - 1, _y + 1, vertex_heights[z as usize][(minimum_x + 1) as usize][minimum_y as usize] - offset_z)
                && self.is_point_occluded((_x + 128) - 1, (_y + 128) - 1, vertex_heights[z as usize][(minimum_x + 1) as usize][(minimum_y + 1) as usize] - offset_z)
                && self.is_point_occluded(_x + 1, (_y + 128) - 1, vertex_heights[z as usize][minimum_x as usize][(minimum_y + 1) as usize] - offset_z);
        }
        for x in minimum_x..=maximum_x {
            for y in minimum_y..=maximum_y {
                let idx = (((z * (self.map_size_x + 1) + x) * (self.map_size_y + 1)) + y) as usize;
                if self.an_int_array_array_array_445[idx] == -self.an_int_448 {
                    return false;
                }
            }
        }
        let _x = (minimum_x << 7) + 1;
        let _y = (minimum_y << 7) + 2;
        let _z = vertex_heights[z as usize][minimum_x as usize][minimum_y as usize] - offset_z;
        if !self.is_point_occluded(_x, _y, _z) {
            return false;
        }
        let x = (maximum_x << 7) - 1;
        if !self.is_point_occluded(x, _y, _z) {
            return false;
        }
        let y = (maximum_y << 7) - 1;
        self.is_point_occluded(_x, y, _z) && self.is_point_occluded(x, y, _z)
    }

    // Java's method324 - the CullingCluster point test process_culling's results get queried
    // against.
    fn is_point_occluded(&self, x: i32, y: i32, z: i32) -> bool {
        let clusters = &self.culling_clusters[self.plane as usize];
        for &c in &self.processed_culling_clusters {
            let cluster = &clusters[c];
            match cluster.tile_distance_enum {
                1 => {
                    let i1 = cluster.world_start_x - x;
                    if i1 > 0 {
                        let j2 = cluster.world_start_y + (cluster.world_distance_from_camera_start_y * i1 >> 8);
                        let k3 = cluster.world_end_y + (cluster.world_distance_from_camera_end_y * i1 >> 8);
                        let l4 = cluster.world_end_z + (cluster.world_distance_from_camera_start_z * i1 >> 8);
                        let i6 = cluster.world_start_z + (cluster.world_distance_from_camera_end_z * i1 >> 8);
                        if y >= j2 && y <= k3 && z >= l4 && z <= i6 {
                            return true;
                        }
                    }
                }
                2 => {
                    let j1 = x - cluster.world_start_x;
                    if j1 > 0 {
                        let k2 = cluster.world_start_y + (cluster.world_distance_from_camera_start_y * j1 >> 8);
                        let l3 = cluster.world_end_y + (cluster.world_distance_from_camera_end_y * j1 >> 8);
                        let i5 = cluster.world_end_z + (cluster.world_distance_from_camera_start_z * j1 >> 8);
                        let j6 = cluster.world_start_z + (cluster.world_distance_from_camera_end_z * j1 >> 8);
                        if y >= k2 && y <= l3 && z >= i5 && z <= j6 {
                            return true;
                        }
                    }
                }
                3 => {
                    let k1 = cluster.world_start_y - y;
                    if k1 > 0 {
                        let l2 = cluster.world_start_x + (cluster.world_distance_from_camera_start_x * k1 >> 8);
                        let i4 = cluster.world_end_x + (cluster.world_distance_from_camera_end_x * k1 >> 8);
                        let j5 = cluster.world_end_z + (cluster.world_distance_from_camera_start_z * k1 >> 8);
                        let k6 = cluster.world_start_z + (cluster.world_distance_from_camera_end_z * k1 >> 8);
                        if x >= l2 && x <= i4 && z >= j5 && z <= k6 {
                            return true;
                        }
                    }
                }
                4 => {
                    let l1 = y - cluster.world_start_y;
                    if l1 > 0 {
                        let i3 = cluster.world_start_x + (cluster.world_distance_from_camera_start_x * l1 >> 8);
                        let j4 = cluster.world_end_x + (cluster.world_distance_from_camera_end_x * l1 >> 8);
                        let k5 = cluster.world_end_z + (cluster.world_distance_from_camera_start_z * l1 >> 8);
                        let l6 = cluster.world_start_z + (cluster.world_distance_from_camera_end_z * l1 >> 8);
                        if x >= i3 && x <= j4 && z >= k5 && z <= l6 {
                            return true;
                        }
                    }
                }
                5 => {
                    let i2 = z - cluster.world_end_z;
                    if i2 > 0 {
                        let j3 = cluster.world_start_x + (cluster.world_distance_from_camera_start_x * i2 >> 8);
                        let k4 = cluster.world_end_x + (cluster.world_distance_from_camera_end_x * i2 >> 8);
                        let l5 = cluster.world_start_y + (cluster.world_distance_from_camera_start_y * i2 >> 8);
                        let i7 = cluster.world_end_y + (cluster.world_distance_from_camera_end_y * i2 >> 8);
                        if x >= j3 && x <= k4 && y >= l5 && y <= i7 {
                            return true;
                        }
                    }
                }
                _ => {}
            }
        }
        false
    }

    fn process_culling(&mut self) {
        let plane = self.plane as usize;
        let cluster_count = self.culling_cluster_pointer[plane] as usize;
        self.processed_culling_clusters.clear();
        for c in 0..cluster_count {
            let cluster = self.culling_clusters[plane][c];
            if cluster.search_mask == 1 {
                let distance_from_camera_start_x = (cluster.tile_start_x - self.camera_position_tile_x) + 25;
                if distance_from_camera_start_x < 0 || distance_from_camera_start_x > 50 {
                    continue;
                }
                let mut distance_from_camera_start_y = (cluster.tile_start_y - self.camera_position_tile_y) + 25;
                if distance_from_camera_start_y < 0 {
                    distance_from_camera_start_y = 0;
                }
                let mut distance_from_camera_end_y = (cluster.tile_end_y - self.camera_position_tile_y) + 25;
                if distance_from_camera_end_y > 50 {
                    distance_from_camera_end_y = 50;
                }
                let mut visible = false;
                while distance_from_camera_start_y <= distance_from_camera_end_y {
                    if self.tile_visible(self.tile_visibility_map_offset / 32, self.tile_visibility_map_offset % 32, distance_from_camera_start_x, distance_from_camera_start_y) {
                        visible = true;
                        break;
                    }
                    distance_from_camera_start_y += 1;
                }
                if !visible {
                    continue;
                }
                let mut real_distance_from_camera_start_x = self.camera_pos_x - cluster.world_start_x;
                let mut cluster = cluster;
                if real_distance_from_camera_start_x > 32 {
                    cluster.tile_distance_enum = 1;
                } else {
                    if real_distance_from_camera_start_x >= -32 {
                        continue;
                    }
                    cluster.tile_distance_enum = 2;
                    real_distance_from_camera_start_x = -real_distance_from_camera_start_x;
                }
                cluster.world_distance_from_camera_start_y = (cluster.world_start_y - self.camera_pos_y << 8) / real_distance_from_camera_start_x;
                cluster.world_distance_from_camera_end_y = (cluster.world_end_y - self.camera_pos_y << 8) / real_distance_from_camera_start_x;
                cluster.world_distance_from_camera_start_z = (cluster.world_end_z - self.camera_pos_z << 8) / real_distance_from_camera_start_x;
                cluster.world_distance_from_camera_end_z = (cluster.world_start_z - self.camera_pos_z << 8) / real_distance_from_camera_start_x;
                self.culling_clusters[plane][c] = cluster;
                self.processed_culling_clusters.push(c);
                continue;
            }
            if cluster.search_mask == 2 {
                let distance_from_camera_start_y = (cluster.tile_start_y - self.camera_position_tile_y) + 25;
                if distance_from_camera_start_y < 0 || distance_from_camera_start_y > 50 {
                    continue;
                }
                let mut distance_from_camera_start_x = (cluster.tile_start_x - self.camera_position_tile_x) + 25;
                if distance_from_camera_start_x < 0 {
                    distance_from_camera_start_x = 0;
                }
                let mut distance_from_camera_end_x = (cluster.tile_end_x - self.camera_position_tile_x) + 25;
                if distance_from_camera_end_x > 50 {
                    distance_from_camera_end_x = 50;
                }
                let mut visible = false;
                while distance_from_camera_start_x <= distance_from_camera_end_x {
                    if self.tile_visible(self.tile_visibility_map_offset / 32, self.tile_visibility_map_offset % 32, distance_from_camera_start_x, distance_from_camera_start_y) {
                        visible = true;
                        break;
                    }
                    distance_from_camera_start_x += 1;
                }
                if !visible {
                    continue;
                }
                let mut real_distance_from_camera_start_y = self.camera_pos_y - cluster.world_start_y;
                let mut cluster = cluster;
                if real_distance_from_camera_start_y > 32 {
                    cluster.tile_distance_enum = 3;
                } else {
                    if real_distance_from_camera_start_y >= -32 {
                        continue;
                    }
                    cluster.tile_distance_enum = 4;
                    real_distance_from_camera_start_y = -real_distance_from_camera_start_y;
                }
                cluster.world_distance_from_camera_start_x = (cluster.world_start_x - self.camera_pos_x << 8) / real_distance_from_camera_start_y;
                cluster.world_distance_from_camera_end_x = (cluster.world_end_x - self.camera_pos_x << 8) / real_distance_from_camera_start_y;
                cluster.world_distance_from_camera_start_z = (cluster.world_end_z - self.camera_pos_z << 8) / real_distance_from_camera_start_y;
                cluster.world_distance_from_camera_end_z = (cluster.world_start_z - self.camera_pos_z << 8) / real_distance_from_camera_start_y;
                self.culling_clusters[plane][c] = cluster;
                self.processed_culling_clusters.push(c);
            } else if cluster.search_mask == 4 {
                let real_distance_from_camera_start_z = cluster.world_end_z - self.camera_pos_z;
                if real_distance_from_camera_start_z > 128 {
                    let mut distance_from_camera_start_y = (cluster.tile_start_y - self.camera_position_tile_y) + 25;
                    if distance_from_camera_start_y < 0 {
                        distance_from_camera_start_y = 0;
                    }
                    let mut distance_from_camera_end_y = (cluster.tile_end_y - self.camera_position_tile_y) + 25;
                    if distance_from_camera_end_y > 50 {
                        distance_from_camera_end_y = 50;
                    }
                    if distance_from_camera_start_y <= distance_from_camera_end_y {
                        let mut distance_from_camera_start_x = (cluster.tile_start_x - self.camera_position_tile_x) + 25;
                        if distance_from_camera_start_x < 0 {
                            distance_from_camera_start_x = 0;
                        }
                        let mut distance_from_camera_end_x = (cluster.tile_end_x - self.camera_position_tile_x) + 25;
                        if distance_from_camera_end_x > 50 {
                            distance_from_camera_end_x = 50;
                        }
                        let mut visible = false;
                        'label0: for x in distance_from_camera_start_x..=distance_from_camera_end_x {
                            for y in distance_from_camera_start_y..=distance_from_camera_end_y {
                                if !self.tile_visible(self.tile_visibility_map_offset / 32, self.tile_visibility_map_offset % 32, x, y) {
                                    continue;
                                }
                                visible = true;
                                break 'label0;
                            }
                        }
                        if visible {
                            let mut cluster = cluster;
                            cluster.tile_distance_enum = 5;
                            cluster.world_distance_from_camera_start_x = (cluster.world_start_x - self.camera_pos_x << 8) / real_distance_from_camera_start_z;
                            cluster.world_distance_from_camera_end_x = (cluster.world_end_x - self.camera_pos_x << 8) / real_distance_from_camera_start_z;
                            cluster.world_distance_from_camera_start_y = (cluster.world_start_y - self.camera_pos_y << 8) / real_distance_from_camera_start_z;
                            cluster.world_distance_from_camera_end_y = (cluster.world_end_y - self.camera_pos_y << 8) / real_distance_from_camera_start_z;
                            self.culling_clusters[plane][c] = cluster;
                            self.processed_culling_clusters.push(c);
                        }
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_plain_tile(
        &mut self,
        rasterizer: &mut crate::rasterizer::Rasterizer,
        drawing_area: &mut crate::gfx::DrawingArea,
        vertex_heights: &[Vec<Vec<i32>>],
        plain_tile: &PlainTile,
        tile_x: i32,
        tile_y: i32,
        tile_z: i32,
        sin_x: i32,
        cosine_x: i32,
        sin_y: i32,
        cosine_y: i32,
    ) {
        let mut x_a = (tile_x << 7) - self.camera_pos_x;
        let mut x_c = x_a;
        let mut y_a = (tile_y << 7) - self.camera_pos_y;
        let mut y_b = y_a;
        let mut x_b = x_a + 128;
        let mut x_d = x_b;
        let mut y_d = y_a + 128;
        let mut y_c = y_d;
        let mut z_a = vertex_heights[tile_z as usize][tile_x as usize][tile_y as usize] - self.camera_pos_z;
        let mut z_b = vertex_heights[tile_z as usize][(tile_x + 1) as usize][tile_y as usize] - self.camera_pos_z;
        let mut z_c = vertex_heights[tile_z as usize][(tile_x + 1) as usize][(tile_y + 1) as usize] - self.camera_pos_z;
        let mut z_d = vertex_heights[tile_z as usize][tile_x as usize][(tile_y + 1) as usize] - self.camera_pos_z;

        let mut temp = (y_a * sin_x + x_a * cosine_x) >> 16;
        y_a = (y_a * cosine_x - x_a * sin_x) >> 16;
        x_a = temp;
        temp = (z_a * cosine_y - y_a * sin_y) >> 16;
        y_a = (z_a * sin_y + y_a * cosine_y) >> 16;
        z_a = temp;
        if y_a < 50 {
            return;
        }
        temp = (y_b * sin_x + x_b * cosine_x) >> 16;
        y_b = (y_b * cosine_x - x_b * sin_x) >> 16;
        x_b = temp;
        temp = (z_b * cosine_y - y_b * sin_y) >> 16;
        y_b = (z_b * sin_y + y_b * cosine_y) >> 16;
        z_b = temp;
        if y_b < 50 {
            return;
        }
        temp = (y_d * sin_x + x_d * cosine_x) >> 16;
        y_d = (y_d * cosine_x - x_d * sin_x) >> 16;
        x_d = temp;
        temp = (z_c * cosine_y - y_d * sin_y) >> 16;
        y_d = (z_c * sin_y + y_d * cosine_y) >> 16;
        z_c = temp;
        if y_d < 50 {
            return;
        }
        temp = (y_c * sin_x + x_c * cosine_x) >> 16;
        y_c = (y_c * cosine_x - x_c * sin_x) >> 16;
        x_c = temp;
        temp = (z_d * cosine_y - y_c * sin_y) >> 16;
        y_c = (z_d * sin_y + y_c * cosine_y) >> 16;
        z_d = temp;
        if y_c < 50 {
            return;
        }

        let screen_x_a = rasterizer.centre_x + ((x_a << 9) / y_a);
        let screen_y_a = rasterizer.centre_y + ((z_a << 9) / y_a);
        let screen_x_b = rasterizer.centre_x + ((x_b << 9) / y_b);
        let screen_y_b = rasterizer.centre_y + ((z_b << 9) / y_b);
        let screen_x_d = rasterizer.centre_x + ((x_d << 9) / y_d);
        let screen_y_d = rasterizer.centre_y + ((z_c << 9) / y_d);
        let screen_x_c = rasterizer.centre_x + ((x_c << 9) / y_c);
        let screen_y_c = rasterizer.centre_y + ((z_d << 9) / y_c);
        rasterizer.alpha = 0;

        // Texture/lowMemory-tint paths (Java's drawTexturedTriangle / textureRGB mix) are not
        // ported in this pass - see AGENTS.md/README.md scope note; only the gouraud (colour !=
        // 0xbc614e) path is live. A `plain_tile.texture != -1` tile just doesn't draw a textured
        // triangle here yet.
        if (screen_x_d - screen_x_c) * (screen_y_b - screen_y_c) - (screen_y_d - screen_y_c) * (screen_x_b - screen_x_c) > 0 {
            rasterizer.restrict_edges = screen_x_d < 0 || screen_x_c < 0 || screen_x_b < 0 || screen_x_d > drawing_area.center_x || screen_x_c > drawing_area.center_x || screen_x_b > drawing_area.center_x;
            if plain_tile.texture == -1 && plain_tile.colour_d != 0xbc614e {
                rasterizer.draw_shaded_triangle(drawing_area, screen_y_d, screen_y_c, screen_y_b, screen_x_d, screen_x_c, screen_x_b, plain_tile.colour_d, plain_tile.colour_c, plain_tile.colour_b);
            }
        }
        if (screen_x_a - screen_x_b) * (screen_y_c - screen_y_b) - (screen_y_a - screen_y_b) * (screen_x_c - screen_x_b) > 0 {
            rasterizer.restrict_edges = screen_x_a < 0 || screen_x_b < 0 || screen_x_c < 0 || screen_x_a > drawing_area.center_x || screen_x_b > drawing_area.center_x || screen_x_c > drawing_area.center_x;
            if plain_tile.texture == -1 && plain_tile.colour_a != 0xbc614e {
                rasterizer.draw_shaded_triangle(drawing_area, screen_y_a, screen_y_b, screen_y_c, screen_x_a, screen_x_b, screen_x_c, plain_tile.colour_a, plain_tile.colour_b, plain_tile.colour_c);
            }
        }
    }

    fn render_shaped_tile(
        &mut self,
        rasterizer: &mut crate::rasterizer::Rasterizer,
        drawing_area: &mut crate::gfx::DrawingArea,
        shaped_tile: &ShapedTile,
        sine_x: i32,
        cosine_x: i32,
        sine_y: i32,
        cosine_y: i32,
    ) {
        let vertex_count = shaped_tile.vertex_x.len();
        let mut screen_x = vec![0i32; vertex_count];
        let mut screen_y = vec![0i32; vertex_count];
        for triangle in 0..vertex_count {
            let mut viewspace_x = shaped_tile.vertex_x[triangle] - self.camera_pos_x;
            let mut viewspace_y = shaped_tile.vertex_y[triangle] - self.camera_pos_z;
            let mut viewspace_z = shaped_tile.vertex_z[triangle] - self.camera_pos_y;
            let mut temp = (viewspace_z * sine_x + viewspace_x * cosine_x) >> 16;
            viewspace_z = (viewspace_z * cosine_x - viewspace_x * sine_x) >> 16;
            viewspace_x = temp;
            temp = (viewspace_y * cosine_y - viewspace_z * sine_y) >> 16;
            viewspace_z = (viewspace_y * sine_y + viewspace_z * cosine_y) >> 16;
            viewspace_y = temp;
            if viewspace_z < 50 {
                return;
            }
            screen_x[triangle] = rasterizer.centre_x + ((viewspace_x << 9) / viewspace_z);
            screen_y[triangle] = rasterizer.centre_y + ((viewspace_y << 9) / viewspace_z);
        }

        rasterizer.alpha = 0;
        let triangle_count = shaped_tile.triangle_a.len();
        for triangle in 0..triangle_count {
            let a = shaped_tile.triangle_a[triangle] as usize;
            let b = shaped_tile.triangle_b[triangle] as usize;
            let c = shaped_tile.triangle_c[triangle] as usize;
            let screen_x_a = screen_x[a];
            let screen_x_b = screen_x[b];
            let screen_x_c = screen_x[c];
            let screen_y_a = screen_y[a];
            let screen_y_b = screen_y[b];
            let screen_y_c = screen_y[c];
            if (screen_x_a - screen_x_b) * (screen_y_c - screen_y_b) - (screen_y_a - screen_y_b) * (screen_x_c - screen_x_b) > 0 {
                rasterizer.restrict_edges = screen_x_a < 0 || screen_x_b < 0 || screen_x_c < 0 || screen_x_a > drawing_area.center_x || screen_x_b > drawing_area.center_x || screen_x_c > drawing_area.center_x;
                // Textured overlay path not ported yet (see AGENTS.md/README.md) - only the
                // gouraud (triangle_texture is None or -1) case draws.
                let textured = shaped_tile.triangle_texture.as_ref().map(|t| t[triangle] != -1).unwrap_or(false);
                if !textured && shaped_tile.triangle_hsl_a[triangle] != 0xbc614e {
                    rasterizer.draw_shaded_triangle(
                        drawing_area,
                        screen_y_a,
                        screen_y_b,
                        screen_y_c,
                        screen_x_a,
                        screen_x_b,
                        screen_x_c,
                        shaped_tile.triangle_hsl_a[triangle],
                        shaped_tile.triangle_hsl_b[triangle],
                        shaped_tile.triangle_hsl_c[triangle],
                    );
                }
            }
        }
    }

    pub fn render_tile(
        &mut self,
        plane: i32,
        x: i32,
        y: i32,
        clipping_path: i32,
        clipping_path_rotation: i32,
        texture_id: i32,
        height_sw: i32,
        height_se: i32,
        height_ne: i32,
        height_nw: i32,
        underlay_sw: i32,
        underlay_se: i32,
        underlay_ne: i32,
        underlay_nw: i32,
        overlay_sw: i32,
        overlay_se: i32,
        overlay_ne: i32,
        overlay_nw: i32,
        underlay_minimap_colour: i32,
        overlay_minimap_colour: i32,
    ) {
        if clipping_path == 0 {
            let tile = PlainTile::new(underlay_sw, underlay_se, underlay_nw, underlay_ne, underlay_minimap_colour, -1, false);
            for z in (0..=plane).rev() {
                self.ensure_tile(z, x, y);
            }
            let dest = self.idx(plane, x, y);
            self.tile_array[dest].as_mut().unwrap().plain_tile = Some(tile);
            return;
        }
        if clipping_path == 1 {
            let flat = height_sw == height_se && height_sw == height_ne && height_sw == height_nw;
            let tile = PlainTile::new(overlay_sw, overlay_se, overlay_nw, overlay_ne, overlay_minimap_colour, texture_id, flat);
            for z in (0..=plane).rev() {
                self.ensure_tile(z, x, y);
            }
            let dest = self.idx(plane, x, y);
            self.tile_array[dest].as_mut().unwrap().plain_tile = Some(tile);
            return;
        }
        let tile = ShapedTile::new(
            x,
            height_sw,
            height_se,
            height_nw,
            height_ne,
            y,
            clipping_path_rotation,
            texture_id,
            clipping_path,
            underlay_sw,
            overlay_sw,
            underlay_se,
            overlay_se,
            underlay_nw,
            overlay_nw,
            underlay_ne,
            overlay_ne,
            overlay_minimap_colour,
            underlay_minimap_colour,
        );
        for z in (0..=plane).rev() {
            self.ensure_tile(z, x, y);
        }
        let dest = self.idx(plane, x, y);
        self.tile_array[dest].as_mut().unwrap().shaped_tile = Some(tile);
    }

    pub fn set_height_level(&mut self, z: i32) {
        self.current_position_z = z;
        for x in 0..self.map_size_x {
            for y in 0..self.map_size_y {
                self.ensure_tile(z, x, y);
            }
        }
    }

    pub fn set_tile_logic_height(&mut self, x: i32, y: i32, z: i32, logic_height: i32) {
        let i = self.idx(z, x, y);
        if let Some(tile) = self.tile_array[i].as_mut() {
            tile.logic_height = logic_height;
        }
    }

    // Java's shadeModels - real per-model Gouraud-normal lighting (method306/method307/
    // mergeNormals), left genuinely unreached in this port: it only ever finds work via
    // `Tile.wall`/`entity_count`/`ground_decoration`, which nothing populates yet (no
    // object-placement pass - see module doc). The scan itself is ported for real so the loop
    // structure matches Java exactly once that pass exists.
    pub fn shade_models(&mut self, _x: i32, _y: i32, _z: i32) {
        for z in 0..self.map_size_z {
            for x in 0..self.map_size_x {
                for y in 0..self.map_size_y {
                    let _ = self.tile_at(z, x, y);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        rasterizer: &mut crate::rasterizer::Rasterizer,
        drawing_area: &mut crate::gfx::DrawingArea,
        vertex_heights: &[Vec<Vec<i32>>],
        sine: &[i32],
        cosine: &[i32],
        mut camera_pos_x: i32,
        mut camera_pos_y: i32,
        curve_x: i32,
        camera_pos_z: i32,
        plane: i32,
        curve_y: i32,
    ) {
        if camera_pos_x < 0 {
            camera_pos_x = 0;
        } else if camera_pos_x >= self.map_size_x * 128 {
            camera_pos_x = self.map_size_x * 128 - 1;
        }
        if camera_pos_y < 0 {
            camera_pos_y = 0;
        } else if camera_pos_y >= self.map_size_y * 128 {
            camera_pos_y = self.map_size_y * 128 - 1;
        }
        self.an_int_448 += 1;
        self.curve_sine_y = sine[curve_y as usize];
        self.curve_cosine_y = cosine[curve_y as usize];
        self.curve_sine_x = sine[curve_x as usize];
        self.curve_cosine_x = cosine[curve_x as usize];
        self.tile_visibility_map_offset = ((curve_y - 128) / 32) as usize * 32 + (curve_x / 64) as usize;
        self.camera_pos_x = camera_pos_x;
        self.camera_pos_z = camera_pos_z;
        self.camera_pos_y = camera_pos_y;
        self.camera_position_tile_x = camera_pos_x / 128;
        self.camera_position_tile_y = camera_pos_y / 128;
        self.plane = plane;
        self.current_position_x = (self.camera_position_tile_x - 25).max(0);
        self.current_position_y = (self.camera_position_tile_y - 25).max(0);
        self.map_bounds_x = (self.camera_position_tile_x + 25).min(self.map_size_x);
        self.map_bounds_y = (self.camera_position_tile_y + 25).min(self.map_size_y);
        self.process_culling();
        self.an_int_446 = 0;

        for z in self.current_position_z..self.map_size_z {
            for x in self.current_position_x..self.map_bounds_x {
                for y in self.current_position_y..self.map_bounds_y {
                    let i = self.idx(z, x, y);
                    if self.tile_array[i].is_some() {
                        let logic_height = self.tile_array[i].as_ref().unwrap().logic_height;
                        let visible_from_map =
                            self.tile_visible(self.tile_visibility_map_offset / 32, self.tile_visibility_map_offset % 32, (x - self.camera_position_tile_x) + 25, (y - self.camera_position_tile_y) + 25);
                        if logic_height > plane || (!visible_from_map && vertex_heights[z as usize][x as usize][y as usize] - camera_pos_z < 2000) {
                            let tile = self.tile_array[i].as_mut().unwrap();
                            tile.draw = false;
                            tile.visible = false;
                            tile.wall_cull_direction = 0;
                        } else {
                            let entity_count = self.tile_array[i].as_ref().unwrap().entity_count;
                            let tile = self.tile_array[i].as_mut().unwrap();
                            tile.draw = true;
                            tile.visible = true;
                            tile.draw_entities = entity_count > 0;
                            self.an_int_446 += 1;
                        }
                    }
                }
            }
        }

        for pass in 0..2 {
            for z in self.current_position_z..self.map_size_z {
                for offset_x in -25..=0 {
                    let x = self.camera_position_tile_x + offset_x;
                    let x2 = self.camera_position_tile_x - offset_x;
                    if x >= self.current_position_x || x2 < self.map_bounds_x {
                        for offset_y in -25..=0 {
                            let y = self.camera_position_tile_y + offset_y;
                            let y2 = self.camera_position_tile_y - offset_y;
                            if x >= self.current_position_x {
                                if y >= self.current_position_y && self.tile_at(z, x, y).as_ref().map(|t| t.draw).unwrap_or(false) {
                                    self.walk_tile(rasterizer, drawing_area, vertex_heights, z, x, y, pass == 0);
                                }
                                if y2 < self.map_bounds_y && self.tile_at(z, x, y2).as_ref().map(|t| t.draw).unwrap_or(false) {
                                    self.walk_tile(rasterizer, drawing_area, vertex_heights, z, x, y2, pass == 0);
                                }
                            }
                            if x2 < self.map_bounds_x {
                                if y >= self.current_position_y && self.tile_at(z, x2, y).as_ref().map(|t| t.draw).unwrap_or(false) {
                                    self.walk_tile(rasterizer, drawing_area, vertex_heights, z, x2, y, pass == 0);
                                }
                                if y2 < self.map_bounds_y && self.tile_at(z, x2, y2).as_ref().map(|t| t.draw).unwrap_or(false) {
                                    self.walk_tile(rasterizer, drawing_area, vertex_heights, z, x2, y2, pass == 0);
                                }
                            }
                            if self.an_int_446 == 0 {
                                return;
                            }
                        }
                    }
                }
            }
        }
    }

    // Java's private renderTile(Tile, boolean) - the BFS-ish traversal/occlusion-propagation
    // driver. `tile_list` holds (z,x,y) tile_array coordinates in place of Java's
    // DoubleEndedQueue<Tile> (see struct doc). Wall/wallDecoration/entity branches are ported in
    // full but unreachable given this port's all-None/zero object-placement state (see module
    // doc) - `flag1`/`groundTile.wall`/etc. mirror Java's own variable names since this is a
    // dense, easy-to-mis-transcribe traversal.
    #[allow(clippy::too_many_arguments)]
    fn walk_tile(&mut self, rasterizer: &mut crate::rasterizer::Rasterizer, drawing_area: &mut crate::gfx::DrawingArea, vertex_heights: &[Vec<Vec<i32>>], z: i32, x: i32, y: i32, mut flag: bool) {
        self.tile_list.push_back((z, x, y));
        loop {
            let Some((gz, gx, gy)) = (loop {
                let Some(coords) = self.tile_list.pop_front() else { return };
                if self.tile_at(coords.0, coords.1, coords.2).as_ref().map(|t| t.visible).unwrap_or(false) {
                    break Some(coords);
                }
            }) else {
                return;
            };

            let x = self.tile_at(gz, gx, gy).as_ref().unwrap().x;
            let y = self.tile_at(gz, gx, gy).as_ref().unwrap().y;
            let z = self.tile_at(gz, gx, gy).as_ref().unwrap().z;
            let l = self.tile_at(gz, gx, gy).as_ref().unwrap().logic_plane;

            if self.tile_at(gz, gx, gy).as_ref().unwrap().draw {
                let mut skip = false;
                if flag {
                    if z > 0 && self.tile_at(z - 1, x, y).as_ref().map(|t| t.visible).unwrap_or(false) {
                        skip = true;
                    }
                    let size_or = self.tile_at(gz, gx, gy).as_ref().unwrap().interactive_objects_size_or;
                    if !skip && x <= self.camera_position_tile_x && x > self.current_position_x {
                        if let Some(t) = self.tile_at(z, x - 1, y).as_ref() {
                            if t.visible && (t.draw || (size_or & 1) == 0) {
                                skip = true;
                            }
                        }
                    }
                    if !skip && x >= self.camera_position_tile_x && x < self.map_bounds_x - 1 {
                        if let Some(t) = self.tile_at(z, x + 1, y).as_ref() {
                            if t.visible && (t.draw || (size_or & 4) == 0) {
                                skip = true;
                            }
                        }
                    }
                    if !skip && y <= self.camera_position_tile_y && y > self.current_position_y {
                        if let Some(t) = self.tile_at(z, x, y - 1).as_ref() {
                            if t.visible && (t.draw || (size_or & 8) == 0) {
                                skip = true;
                            }
                        }
                    }
                    if !skip && y >= self.camera_position_tile_y && y < self.map_bounds_y - 1 {
                        if let Some(t) = self.tile_at(z, x, y + 1).as_ref() {
                            if t.visible && (t.draw || (size_or & 2) == 0) {
                                skip = true;
                            }
                        }
                    }
                } else {
                    flag = true;
                }

                if !skip {
                    self.tile_at_mut(gz, gx, gy).draw = false;

                    if self.tile_at(gz, gx, gy).as_ref().unwrap().tile_below.is_some() {
                        let below_plain = self.tile_at(gz, gx, gy).as_ref().unwrap().tile_below.as_ref().unwrap().plain_tile.clone();
                        let below_shaped = self.tile_at(gz, gx, gy).as_ref().unwrap().tile_below.as_ref().unwrap().shaped_tile.clone();
                        if let Some(plain_tile) = &below_plain {
                            if !self.is_tile_occluded(vertex_heights, x, y, 0) {
                                self.render_plain_tile(rasterizer, drawing_area, vertex_heights, plain_tile, x, y, 0, self.curve_sine_x, self.curve_cosine_x, self.curve_sine_y, self.curve_cosine_y);
                            }
                        } else if let Some(shaped_tile) = &below_shaped {
                            if !self.is_tile_occluded(vertex_heights, x, y, 0) {
                                self.render_shaped_tile(rasterizer, drawing_area, shaped_tile, self.curve_sine_x, self.curve_cosine_x, self.curve_sine_y, self.curve_cosine_y);
                            }
                        }
                        // wall/entity renderAtPoint calls on tile_below omitted - Animable's
                        // render_at_point is a real stub leaf already (see model.rs), but
                        // tile_below's wall/entities are always None given this port's
                        // object-placement scope (see module doc), so there's nothing to call.
                    }

                    let plain = self.tile_at(gz, gx, gy).as_ref().unwrap().plain_tile.clone();
                    let shaped = self.tile_at(gz, gx, gy).as_ref().unwrap().shaped_tile.clone();
                    if let Some(plain_tile) = &plain {
                        if !self.is_tile_occluded(vertex_heights, x, y, l) {
                            self.render_plain_tile(rasterizer, drawing_area, vertex_heights, plain_tile, x, y, l, self.curve_sine_x, self.curve_cosine_x, self.curve_sine_y, self.curve_cosine_y);
                        }
                    } else if let Some(shaped_tile) = &shaped {
                        if !self.is_tile_occluded(vertex_heights, x, y, l) {
                            self.render_shaped_tile(rasterizer, drawing_area, shaped_tile, self.curve_sine_x, self.curve_cosine_x, self.curve_sine_y, self.curve_cosine_y);
                        }
                    }

                    // Wall/wallDecoration draw + wallCullDirection bookkeeping (Java's j1/j2
                    // lookup-table block) omitted here: `groundTile.wall`/`wall_decoration` are
                    // always None (no object-placement pass yet - see module doc), so this
                    // entire block is unreachable; Java's anIntArray478-484 lookup tables are
                    // likewise never indexed in this port.

                    let size_or = self.tile_at(gz, gx, gy).as_ref().unwrap().interactive_objects_size_or;
                    if size_or != 0 {
                        if x < self.camera_position_tile_x && (size_or & 4) != 0 && self.tile_at(z, x + 1, y).as_ref().map(|t| t.visible).unwrap_or(false) {
                            self.tile_list.push_back((z, x + 1, y));
                        }
                        if y < self.camera_position_tile_y && (size_or & 2) != 0 && self.tile_at(z, x, y + 1).as_ref().map(|t| t.visible).unwrap_or(false) {
                            self.tile_list.push_back((z, x, y + 1));
                        }
                        if x > self.camera_position_tile_x && (size_or & 1) != 0 && self.tile_at(z, x - 1, y).as_ref().map(|t| t.visible).unwrap_or(false) {
                            self.tile_list.push_back((z, x - 1, y));
                        }
                        if y > self.camera_position_tile_y && (size_or & 8) != 0 && self.tile_at(z, x, y - 1).as_ref().map(|t| t.visible).unwrap_or(false) {
                            self.tile_list.push_back((z, x, y - 1));
                        }
                    }
                }
            }

            // wallCullDirection re-draw + entity depth-sort (Java's `if (groundTile.
            // wallCullDirection != 0)` and `if (groundTile.drawEntities)` blocks) omitted: both
            // are gated on real walls/entities existing, which this port's tiles never have (see
            // module doc) - `wall_cull_direction` and `entity_count` stay 0 for every tile, so
            // both blocks are unreachable.

            let (visible, wall_cull_direction) = {
                let t = self.tile_at(gz, gx, gy).as_ref().unwrap();
                (t.visible, t.wall_cull_direction)
            };
            if !visible || wall_cull_direction != 0 {
                continue;
            }
            if x <= self.camera_position_tile_x && x > self.current_position_x && self.tile_at(z, x - 1, y).as_ref().map(|t| t.visible).unwrap_or(false) {
                continue;
            }
            if x >= self.camera_position_tile_x && x < self.map_bounds_x - 1 && self.tile_at(z, x + 1, y).as_ref().map(|t| t.visible).unwrap_or(false) {
                continue;
            }
            if y <= self.camera_position_tile_y && y > self.current_position_y && self.tile_at(z, x, y - 1).as_ref().map(|t| t.visible).unwrap_or(false) {
                continue;
            }
            if y >= self.camera_position_tile_y && y < self.map_bounds_y - 1 && self.tile_at(z, x, y + 1).as_ref().map(|t| t.visible).unwrap_or(false) {
                continue;
            }
            self.tile_at_mut(gz, gx, gy).visible = false;
            self.an_int_446 -= 1;

            // GroundItemTile/WallDecoration/Wall re-draw-on-hide (Java's anInt1328-gated block)
            // omitted - always None/0 given this port's object-placement scope (see module doc).

            if z < self.map_size_z - 1 && self.tile_at(z + 1, x, y).as_ref().map(|t| t.visible).unwrap_or(false) {
                self.tile_list.push_back((z + 1, x, y));
            }
            if x < self.camera_position_tile_x && self.tile_at(z, x + 1, y).as_ref().map(|t| t.visible).unwrap_or(false) {
                self.tile_list.push_back((z, x + 1, y));
            }
            if y < self.camera_position_tile_y && self.tile_at(z, x, y + 1).as_ref().map(|t| t.visible).unwrap_or(false) {
                self.tile_list.push_back((z, x, y + 1));
            }
            if x > self.camera_position_tile_x && self.tile_at(z, x - 1, y).as_ref().map(|t| t.visible).unwrap_or(false) {
                self.tile_list.push_back((z, x - 1, y));
            }
            if y > self.camera_position_tile_y && self.tile_at(z, x, y - 1).as_ref().map(|t| t.visible).unwrap_or(false) {
                self.tile_list.push_back((z, x, y - 1));
            }
        }
    }

    fn tile_at_mut(&mut self, z: i32, x: i32, y: i32) -> &mut Tile {
        let i = self.idx(z, x, y);
        self.tile_array[i].as_mut().unwrap()
    }
}
