use std::collections::VecDeque;

use crate::culling_cluster::CullingCluster;
use crate::model::{Animable, Model, PickRequest};
use crate::scene_object::{
    GroundDecoration, GroundItemTile, InteractiveObject, Wall, WallDecoration,
};
use crate::scene_tile::{PlainTile, ShapedTile, SharedEntity, Tile};

const TILE_SHAPE_POINTS: [[i32; 16]; 13] = [
    [0; 16],
    [1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
    [1, 0, 0, 0, 1, 1, 0, 0, 1, 1, 1, 0, 1, 1, 1, 1],
    [1, 1, 0, 0, 1, 1, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0],
    [0, 0, 1, 1, 0, 0, 1, 1, 0, 0, 0, 1, 0, 0, 0, 1],
    [0, 1, 1, 1, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
    [1, 1, 1, 0, 1, 1, 1, 0, 1, 1, 1, 1, 1, 1, 1, 1],
    [1, 1, 0, 0, 1, 1, 0, 0, 1, 1, 0, 0, 1, 1, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 1, 0, 0],
    [1, 1, 1, 1, 1, 1, 1, 1, 0, 1, 1, 1, 0, 0, 1, 1],
    [1, 1, 1, 1, 1, 1, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 1, 1, 0, 1, 1, 1, 0, 1, 1, 1],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 0, 1, 1, 1, 1],
];

const TILE_SHAPE_INDICES: [[i32; 16]; 4] = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    [12, 8, 4, 0, 13, 9, 5, 1, 14, 10, 6, 2, 15, 11, 7, 3],
    [15, 14, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0],
    [3, 7, 11, 15, 2, 6, 10, 14, 1, 5, 9, 13, 0, 4, 8, 12],
];

const FACE_OFFSET_X2: [i32; 4] = [53, -53, -53, 53];
const FACE_OFFSET_Y2: [i32; 4] = [-53, -53, 53, 53];
const FACE_OFFSET_X3: [i32; 4] = [-45, 45, 45, -45];
const FACE_OFFSET_Y3: [i32; 4] = [45, 45, -45, -45];

const AN_INT_ARRAY_478: [i32; 9] = [19, 55, 38, 155, 255, 110, 137, 205, 76];
const AN_INT_ARRAY_479: [i32; 9] = [160, 192, 80, 96, 0, 144, 80, 48, 160];
const AN_INT_ARRAY_480: [i32; 9] = [76, 8, 137, 4, 0, 1, 38, 2, 19];
const AN_INT_ARRAY_481: [i32; 9] = [0, 0, 2, 0, 0, 2, 1, 1, 0];
const AN_INT_ARRAY_482: [i32; 9] = [2, 0, 0, 2, 0, 0, 0, 4, 4];
const AN_INT_ARRAY_483: [i32; 9] = [0, 4, 4, 8, 0, 0, 8, 0, 0];
const AN_INT_ARRAY_484: [i32; 9] = [1, 1, 0, 0, 0, 8, 0, 0, 8];

const TEXTURE_RGB: [i32; 50] = [
    41, 39248, 41, 4643, 41, 41, 41, 41, 41, 41, 41, 41, 41, 41, 41, 43086, 41, 41, 41, 41, 41,
    41, 41, 8602, 41, 28992, 41, 41, 41, 41, 41, 5056, 41, 41, 41, 7079, 41, 41, 41, 41, 41, 41,
    41, 41, 41, 41, 3131, 41, 41, 41,
];

fn mix_colours(colour_a: i32, colour_b: i32) -> i32 {
    let colour_b = ((127 - colour_b) * (colour_a & 0x7f) / 160).clamp(2, 126);
    (colour_a & 0xff80) + colour_b
}

pub struct CollisionMap {
    inset_x: i32,
    inset_y: i32,
    width: i32,
    height: i32,
    pub clipping_data: Vec<Vec<i32>>,
}

impl CollisionMap {
    pub fn new(width: i32, height: i32) -> Self {
        let clipping_data = vec![vec![0i32; height as usize]; width as usize];
        let mut map = CollisionMap {
            inset_x: 0,
            inset_y: 0,
            width,
            height,
            clipping_data,
        };
        map.reset();
        map
    }

    pub fn reset(&mut self) {
        for x in 0..self.width as usize {
            for y in 0..self.height as usize {
                self.clipping_data[x][y] = if x == 0
                    || y == 0
                    || x == self.width as usize - 1
                    || y == self.height as usize - 1
                {
                    0xffffff
                } else {
                    0x1000000
                };
            }
        }
    }

    fn set(&mut self, x: i32, y: i32, flag: i32) {
        self.clipping_data[x as usize][y as usize] |= flag;
    }

    fn unset(&mut self, x: i32, y: i32, flag: i32) {
        self.clipping_data[x as usize][y as usize] &= 0xffffff - flag;
    }

    // Rust-only: reads the clipping flags back out for ground blending, which uses the wall bits
    // to stop a floor colour bleeding through a wall into the tile on the other side.
    pub fn flags(&self, x: i32, y: i32) -> i32 {
        let x = x - self.inset_x;
        let y = y - self.inset_y;
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return 0;
        }
        self.clipping_data[x as usize][y as usize]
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

    pub fn mark_solid_occupant(
        &mut self,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        orientation: i32,
        impenetrable: bool,
    ) {
        let mut occupied = 256;
        if impenetrable {
            occupied += 0x20000;
        }
        let x = x - self.inset_x;
        let y = y - self.inset_y;
        let (width, height) = if orientation == 1 || orientation == 3 {
            (height, width)
        } else {
            (width, height)
        };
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

    pub fn unmark_solid_occupant(
        &mut self,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        orientation: i32,
        impenetrable: bool,
    ) {
        let mut occupied = 256;
        if impenetrable {
            occupied += 0x20000;
        }
        let x = x - self.inset_x;
        let y = y - self.inset_y;
        let (width, height) = if orientation == 1 || orientation == 3 {
            (height, width)
        } else {
            (width, height)
        };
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

    pub fn mark_wall(
        &mut self,
        y: i32,
        orientation: i32,
        x: i32,
        position: i32,
        impenetrable: bool,
    ) {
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

    pub fn unmark_wall(
        &mut self,
        x: i32,
        y: i32,
        position: i32,
        orientation: i32,
        impenetrable: bool,
    ) {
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
    pub fn reached_facing_object(
        &self,
        start_x: i32,
        start_y: i32,
        end_x: i32,
        end_y: i32,
        end_distance_x: i32,
        end_distance_y: i32,
        surroundings: i32,
    ) -> bool {
        let end_x2 = end_x + end_distance_x - 1;
        let end_y2 = end_y + end_distance_y - 1;
        if start_x >= end_x && start_x <= end_x2 && start_y >= end_y && start_y <= end_y2 {
            return true;
        }
        let tile = self.clipping_data[(start_x - self.inset_x) as usize]
            [(start_y - self.inset_y) as usize];
        if start_x == end_x - 1
            && start_y >= end_y
            && start_y <= end_y2
            && tile & 8 == 0
            && surroundings & 8 == 0
        {
            return true;
        }
        if start_x == end_x2 + 1
            && start_y >= end_y
            && start_y <= end_y2
            && tile & 0x80 == 0
            && surroundings & 2 == 0
        {
            return true;
        }
        (start_y == end_y - 1
            && start_x >= end_x
            && start_x <= end_x2
            && tile & 2 == 0
            && surroundings & 4 == 0)
            || (start_y == end_y2 + 1
                && start_x >= end_x
                && start_x <= end_x2
                && tile & 0x20 == 0
                && surroundings & 1 == 0)
    }

    pub fn reached_wall(
        &self,
        start_x: i32,
        start_y: i32,
        end_x: i32,
        end_y: i32,
        end_position: i32,
        end_orientation: i32,
    ) -> bool {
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
                    if start_x == end_x
                        && start_y == end_y + 1
                        && tile_at(start_x, start_y) & 0x1280120 == 0
                    {
                        return true;
                    }
                    if start_x == end_x
                        && start_y == end_y - 1
                        && tile_at(start_x, start_y) & 0x1280102 == 0
                    {
                        return true;
                    }
                }
                1 => {
                    if start_x == end_x && start_y == end_y + 1 {
                        return true;
                    }
                    if start_x == end_x - 1
                        && start_y == end_y
                        && tile_at(start_x, start_y) & 0x1280108 == 0
                    {
                        return true;
                    }
                    if start_x == end_x + 1
                        && start_y == end_y
                        && tile_at(start_x, start_y) & 0x1280180 == 0
                    {
                        return true;
                    }
                }
                2 => {
                    if start_x == end_x + 1 && start_y == end_y {
                        return true;
                    }
                    if start_x == end_x
                        && start_y == end_y + 1
                        && tile_at(start_x, start_y) & 0x1280120 == 0
                    {
                        return true;
                    }
                    if start_x == end_x
                        && start_y == end_y - 1
                        && tile_at(start_x, start_y) & 0x1280102 == 0
                    {
                        return true;
                    }
                }
                3 => {
                    if start_x == end_x && start_y == end_y - 1 {
                        return true;
                    }
                    if start_x == end_x - 1
                        && start_y == end_y
                        && tile_at(start_x, start_y) & 0x1280108 == 0
                    {
                        return true;
                    }
                    if start_x == end_x + 1
                        && start_y == end_y
                        && tile_at(start_x, start_y) & 0x1280180 == 0
                    {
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
                    if start_x == end_x + 1
                        && start_y == end_y
                        && tile_at(start_x, start_y) & 0x1280180 == 0
                    {
                        return true;
                    }
                    if start_x == end_x
                        && start_y == end_y - 1
                        && tile_at(start_x, start_y) & 0x1280102 == 0
                    {
                        return true;
                    }
                }
                1 => {
                    if start_x == end_x - 1
                        && start_y == end_y
                        && tile_at(start_x, start_y) & 0x1280108 == 0
                    {
                        return true;
                    }
                    if start_x == end_x && start_y == end_y + 1 {
                        return true;
                    }
                    if start_x == end_x + 1 && start_y == end_y {
                        return true;
                    }
                    if start_x == end_x
                        && start_y == end_y - 1
                        && tile_at(start_x, start_y) & 0x1280102 == 0
                    {
                        return true;
                    }
                }
                2 => {
                    if start_x == end_x - 1
                        && start_y == end_y
                        && tile_at(start_x, start_y) & 0x1280108 == 0
                    {
                        return true;
                    }
                    if start_x == end_x
                        && start_y == end_y + 1
                        && tile_at(start_x, start_y) & 0x1280120 == 0
                    {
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
                    if start_x == end_x
                        && start_y == end_y + 1
                        && tile_at(start_x, start_y) & 0x1280120 == 0
                    {
                        return true;
                    }
                    if start_x == end_x + 1
                        && start_y == end_y
                        && tile_at(start_x, start_y) & 0x1280180 == 0
                    {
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

    pub fn reached_wall_decoration(
        &self,
        start_x: i32,
        start_y: i32,
        end_x: i32,
        end_y: i32,
        end_position: i32,
        end_orientation: i32,
    ) -> bool {
        if start_x == end_x && start_y == end_y {
            return true;
        }
        let start_x = start_x - self.inset_x;
        let start_y = start_y - self.inset_y;
        let end_x = end_x - self.inset_x;
        let end_y = end_y - self.inset_y;
        let tile_at = |x: i32, y: i32| self.clipping_data[x as usize][y as usize];

        if end_position == 6 || end_position == 7 {
            let end_orientation = if end_position == 7 {
                (end_orientation + 2) & 3
            } else {
                end_orientation
            };
            match end_orientation {
                0 => {
                    if start_x == end_x + 1
                        && start_y == end_y
                        && tile_at(start_x, start_y) & 0x80 == 0
                    {
                        return true;
                    }
                    if start_x == end_x
                        && start_y == end_y - 1
                        && tile_at(start_x, start_y) & 2 == 0
                    {
                        return true;
                    }
                }
                1 => {
                    if start_x == end_x - 1
                        && start_y == end_y
                        && tile_at(start_x, start_y) & 8 == 0
                    {
                        return true;
                    }
                    if start_x == end_x
                        && start_y == end_y - 1
                        && tile_at(start_x, start_y) & 2 == 0
                    {
                        return true;
                    }
                }
                2 => {
                    if start_x == end_x - 1
                        && start_y == end_y
                        && tile_at(start_x, start_y) & 8 == 0
                    {
                        return true;
                    }
                    if start_x == end_x
                        && start_y == end_y + 1
                        && tile_at(start_x, start_y) & 0x20 == 0
                    {
                        return true;
                    }
                }
                3 => {
                    if start_x == end_x + 1
                        && start_y == end_y
                        && tile_at(start_x, start_y) & 0x80 == 0
                    {
                        return true;
                    }
                    if start_x == end_x
                        && start_y == end_y + 1
                        && tile_at(start_x, start_y) & 0x20 == 0
                    {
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

const TILE_FRUSTUM_MARGIN: i32 = 128;
const TILE_FRUSTUM_RISE: i32 = 2048;
const TILE_FRUSTUM_DROP: i32 = 512;

pub struct WorldController {
    map_size_z: i32,
    map_size_x: i32,
    map_size_y: i32,
    tile_array: Vec<Option<Box<Tile>>>,
    an_int_array_array_array_445: Vec<i32>,
    an_int_448: i32,
    interactive_object_cache: Vec<SharedEntity>,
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
    // Java's TILE_VISIBILITY_MAPS flattened into one Vec.
    tile_visibility_maps: Vec<bool>,
    draw_distance: i32,
    visibility_span: usize,
    zoom: i32,
    tile_visibility_map_offset: usize,

    culling_clusters: Vec<Vec<CullingCluster>>,
    culling_cluster_pointer: [i32; 4],
    // Indices into culling_clusters[plane]; Java holds direct references.
    processed_culling_clusters: Vec<usize>,

    tile_list: VecDeque<(i32, i32, i32)>,
    an_int_446: i32,

    clicked: bool,
    click_x: i32,
    click_y: i32,
    clicked_tile_x: i32,
    clicked_tile_y: i32,
    cursor_x: i32,
    cursor_y: i32,
    pick_resource_ids: Vec<i32>,
}





impl WorldController {
    pub fn new(map_size_x: i32, map_size_y: i32) -> Self {
        let map_size_z = 4;
        let draw_distance =
            crate::config::BASE_DRAW_DISTANCE + (map_size_x - crate::config::BASE_SCENE_SIZE).max(0) / 2;
        let mut controller = WorldController {
            map_size_z,
            map_size_x,
            map_size_y,
            tile_array: Vec::new(),
            an_int_array_array_array_445: vec![
                0i32;
                (map_size_z * (map_size_x + 1) * (map_size_y + 1))
                    as usize
            ],
            an_int_448: 0,
            interactive_object_cache: Vec::new(),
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
            draw_distance,
            visibility_span: (crate::config::BASE_DRAW_DISTANCE * 2 + 1) as usize,
            zoom: 0,
            tile_visibility_map_offset: 0,
            culling_clusters: vec![Vec::new(), Vec::new(), Vec::new(), Vec::new()],
            culling_cluster_pointer: [0; 4],
            processed_culling_clusters: Vec::new(),
            tile_list: VecDeque::new(),
            an_int_446: 0,
            clicked: false,
            click_x: 0,
            click_y: 0,
            clicked_tile_x: -1,
            clicked_tile_y: -1,
            cursor_x: 0,
            cursor_y: 0,
            pick_resource_ids: Vec::new(),
        };
        controller.tile_array = (0..map_size_z * map_size_x * map_size_y)
            .map(|_| None)
            .collect();
        controller.init_to_null();
        controller
    }

    fn idx(&self, z: i32, x: i32, y: i32) -> usize {
        ((z * self.map_size_x * self.map_size_y) + (x * self.map_size_y) + y) as usize
    }

    fn tile_at(&self, z: i32, x: i32, y: i32) -> &Option<Box<Tile>> {
        &self.tile_array[self.idx(z, x, y)]
    }

    fn ensure_tile(&mut self, z: i32, x: i32, y: i32) {
        let i = self.idx(z, x, y);
        if self.tile_array[i].is_none() {
            self.tile_array[i] = Some(Box::new(Tile::new(z, x, y)));
        }
    }

    pub fn create_culling_cluster(
        &mut self,
        plane: i32,
        highest_x: i32,
        lowest_x: i32,
        highest_y: i32,
        lowest_y: i32,
        highest_z: i32,
        lowest_z: i32,
        search_mask: i32,
    ) {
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
        self.interactive_object_cache.clear();
    }

    fn remove_entity(&mut self, entity: &SharedEntity) {
        let (z, tile_left, tile_right, tile_top, tile_bottom) = {
            let e = entity.borrow();
            (e.z, e.tile_left, e.tile_right, e.tile_top, e.tile_bottom)
        };
        for x in tile_left..=tile_right {
            for y in tile_top..=tile_bottom {
                let idx = self.idx(z, x, y);
                let Some(tile) = self.tile_array[idx].as_mut() else {
                    continue;
                };
                let mut found = None;
                for e in 0..tile.entity_count as usize {
                    if tile.interactive_objects[e]
                        .as_ref()
                        .is_some_and(|candidate| std::rc::Rc::ptr_eq(candidate, entity))
                    {
                        found = Some(e);
                        break;
                    }
                }
                if let Some(e) = found {
                    tile.entity_count -= 1;
                    for e2 in e..tile.entity_count as usize {
                        tile.interactive_objects[e2] = tile.interactive_objects[e2 + 1].clone();
                        tile.interactive_objects_size[e2] = tile.interactive_objects_size[e2 + 1];
                    }
                    tile.interactive_objects[tile.entity_count as usize] = None;
                }
                tile.interactive_objects_size_or = 0;
                for e in 0..tile.entity_count as usize {
                    tile.interactive_objects_size_or |= tile.interactive_objects_size[e];
                }
            }
        }
    }

    pub fn clear_interactive_object_cache(&mut self) {
        let entities = std::mem::take(&mut self.interactive_object_cache);
        for entity in &entities {
            self.remove_entity(entity);
        }
    }

    fn on_screen(&self, x: i32, y: i32, z: i32) -> bool {
        let l = (y * self.curve_sine_x + x * self.curve_cosine_x) >> 16;
        let i1 = (y * self.curve_cosine_x - x * self.curve_sine_x) >> 16;
        let j1 = (z * self.curve_sine_y + i1 * self.curve_cosine_y) >> 16;
        let k1 = (z * self.curve_cosine_y - i1 * self.curve_sine_y) >> 16;
        if j1 < 50
            || j1 > crate::config::BASE_DRAW_DISTANCE * 128
                + crate::config::FAR_CLIP_MARGIN
                + crate::config::WORLD_ZOOM_MAX
        {
            return false;
        }
        let l1 = self.mid_x + ((l << 9) / j1);
        let i2 = self.mid_y + ((k1 << 9) / j1);
        l1 >= self.left && l1 <= self.right && i2 >= self.top && i2 <= self.bottom
    }

    pub fn setup_viewport(
        &mut self,
        sine: &[i32],
        cosine: &[i32],
        i: i32,
        j: i32,
        viewport_width: i32,
        viewport_height: i32,
        ai: &[i32],
    ) {
        self.left = 0;
        self.top = 0;
        self.right = viewport_width;
        self.bottom = viewport_height;
        self.mid_x = viewport_width / 2;
        self.mid_y = viewport_height / 2;

        let draw_distance = crate::config::BASE_DRAW_DISTANCE;
        let tos_span = (draw_distance * 2 + 3) as usize;
        let tvm_span = self.visibility_span;
        let mut tile_on_screen = vec![false; 9 * 32 * tos_span * tos_span];
        let tos_idx =
            |ay: usize, ax: usize, x: usize, y: usize| ((ay * 32 + ax) * tos_span + x) * tos_span + y;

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
                for x in -(draw_distance + 1)..=(draw_distance + 1) {
                    for y in -(draw_distance + 1)..=(draw_distance + 1) {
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
                        tile_on_screen[tos_idx(
                            angle_pointer_y,
                            angle_pointer_x,
                            (x + draw_distance + 1) as usize,
                            (y + draw_distance + 1) as usize,
                        )] = visible;
                    }
                }
                angle_x += 64;
            }
            angle_y += 32;
        }

        self.tile_visibility_maps = vec![false; 8 * 32 * tvm_span * tvm_span];
        let tvm_idx =
            |ay: usize, ax: usize, x: usize, y: usize| ((ay * 32 + ax) * tvm_span + x) * tvm_span + y;

        for angle_pointer_y in 0..8usize {
            for angle_pointer_x in 0..32usize {
                for relative_x in -draw_distance..draw_distance {
                    for relative_z in -draw_distance..draw_distance {
                        let mut visible = false;
                        'label0: for f in -1..=1i32 {
                            for g in -1..=1i32 {
                                let a = tile_on_screen[tos_idx(
                                    angle_pointer_y,
                                    angle_pointer_x,
                                    (relative_x + f + draw_distance + 1) as usize,
                                    (relative_z + g + draw_distance + 1) as usize,
                                )];
                                let b = tile_on_screen[tos_idx(
                                    angle_pointer_y,
                                    (angle_pointer_x + 1) % 31,
                                    (relative_x + f + draw_distance + 1) as usize,
                                    (relative_z + g + draw_distance + 1) as usize,
                                )];
                                let c = tile_on_screen[tos_idx(
                                    angle_pointer_y + 1,
                                    angle_pointer_x,
                                    (relative_x + f + draw_distance + 1) as usize,
                                    (relative_z + g + draw_distance + 1) as usize,
                                )];
                                let d = tile_on_screen[tos_idx(
                                    angle_pointer_y + 1,
                                    (angle_pointer_x + 1) % 31,
                                    (relative_x + f + draw_distance + 1) as usize,
                                    (relative_z + g + draw_distance + 1) as usize,
                                )];
                                if a || b || c || d {
                                    visible = true;
                                    break 'label0;
                                }
                            }
                        }
                        self.tile_visibility_maps[tvm_idx(
                            angle_pointer_y,
                            angle_pointer_x,
                            (relative_x + draw_distance) as usize,
                            (relative_z + draw_distance) as usize,
                        )] = visible;
                    }
                }
            }
        }
    }

    pub fn draw_distance(&self) -> i32 {
        self.draw_distance
    }

    pub fn set_zoom(&mut self, zoom: i32) {
        self.zoom = zoom;
    }

    pub fn set_draw_distance(&mut self, draw_distance: i32) {
        self.draw_distance = draw_distance.clamp(0, crate::config::MAX_DRAW_DISTANCE);
    }

    fn tile_visible(&self, angle_pointer_y: usize, angle_pointer_x: usize, x: i32, y: i32) -> bool {
        let span = self.visibility_span;
        let filled = (crate::config::BASE_DRAW_DISTANCE * 2) as usize;
        if x < 0 || y < 0 || x as usize >= filled || y as usize >= filled {
            return true;
        }
        self.tile_visibility_maps
            [((angle_pointer_y * 32 + angle_pointer_x) * span + x as usize) * span + y as usize]
    }

    fn in_visibility_map(x: i32, y: i32) -> bool {
        let filled = crate::config::BASE_DRAW_DISTANCE * 2;
        x >= 0 && y >= 0 && x < filled && y < filled
    }

    fn tile_in_frustum(
        &self,
        rasterizer: &crate::rasterizer::Rasterizer,
        drawing_area: &crate::gfx::DrawingArea,
        vertex_heights: &[Vec<Vec<i32>>],
        z: i32,
        x: i32,
        y: i32,
    ) -> bool {
        let plane = &vertex_heights[z as usize];
        let mut ground_min = i32::MAX;
        let mut ground_max = i32::MIN;
        for corner_x in [x, x + 1] {
            let Some(column) = plane.get(corner_x as usize) else {
                return true;
            };
            for corner_y in [y, y + 1] {
                let Some(&height) = column.get(corner_y as usize) else {
                    return true;
                };
                ground_min = ground_min.min(height);
                ground_max = ground_max.max(height);
            }
        }

        let lo_x = (x << 7) - self.camera_pos_x - TILE_FRUSTUM_MARGIN;
        let hi_x = (x << 7) + 128 - self.camera_pos_x + TILE_FRUSTUM_MARGIN;
        let lo_y = (y << 7) - self.camera_pos_y - TILE_FRUSTUM_MARGIN;
        let hi_y = (y << 7) + 128 - self.camera_pos_y + TILE_FRUSTUM_MARGIN;
        let lo_z = ground_min - TILE_FRUSTUM_RISE - self.camera_pos_z;
        let hi_z = ground_max + TILE_FRUSTUM_DROP - self.camera_pos_z;

        let left = rasterizer.centre_x as i64;
        let right = (drawing_area.width - rasterizer.centre_x) as i64;
        let top = rasterizer.centre_y as i64;
        let bottom = (drawing_area.height - rasterizer.centre_y) as i64;

        let mut behind_near = true;
        let mut off_left = true;
        let mut off_right = true;
        let mut off_top = true;
        let mut off_bottom = true;

        for corner_x in [lo_x, hi_x] {
            for corner_y in [lo_y, hi_y] {
                let rotated_x =
                    (corner_y * self.curve_sine_x + corner_x * self.curve_cosine_x) >> 16;
                let rotated_y =
                    (corner_y * self.curve_cosine_x - corner_x * self.curve_sine_x) >> 16;
                for corner_z in [lo_z, hi_z] {
                    let depth =
                        ((corner_z * self.curve_sine_y + rotated_y * self.curve_cosine_y) >> 16)
                            as i64;
                    let height =
                        ((corner_z * self.curve_cosine_y - rotated_y * self.curve_sine_y) >> 16)
                            as i64;
                    let across = (rotated_x as i64) << 9;
                    let up = height << 9;
                    if depth >= 50 {
                        behind_near = false;
                    }
                    if across + left * depth >= 0 {
                        off_left = false;
                    }
                    if across - right * depth <= 0 {
                        off_right = false;
                    }
                    if up + top * depth >= 0 {
                        off_top = false;
                    }
                    if up - bottom * depth <= 0 {
                        off_bottom = false;
                    }
                }
            }
        }

        !(behind_near || off_left || off_right || off_top || off_bottom)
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
                    if let Some(entity) = moved_tile.interactive_objects[e].as_ref() {
                        let mut entity = entity.borrow_mut();
                        if (entity.uid >> 29 & 3) == 2
                            && entity.tile_left == x
                            && entity.tile_top == y
                        {
                            entity.z -= 1;
                        }
                    }
                }
            }
        }
        self.ensure_tile(0, x, y);
        let i0 = self.idx(0, x, y);
        self.tile_array[i0].as_mut().unwrap().tile_below = tile;
        let i3 = self.idx(3, x, y);
        self.tile_array[i3] = None;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_wall(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        draw_height: i32,
        orientation: i32,
        orientation2: i32,
        uid: i32,
        primary: Option<Animable>,
        secondary: Option<Animable>,
        obj_conf: i8,
    ) {
        if primary.is_none() && secondary.is_none() {
            return;
        }
        let wall = Wall {
            x: x * 128 + 64,
            y: y * 128 + 64,
            z: draw_height,
            orientation,
            orientation2,
            primary,
            secondary,
            uid,
            obj_conf,
        };
        for _z in (0..=z).rev() {
            self.ensure_tile(_z, x, y);
        }
        let dest = self.idx(z, x, y);
        self.tile_array[dest].as_mut().unwrap().wall = Some(Box::new(wall));
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_wall_decoration(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        draw_height: i32,
        offset_x: i32,
        offset_y: i32,
        face: i32,
        uid: i32,
        renderable: Option<Animable>,
        obj_conf: i8,
        face_bits: i32,
    ) {
        if renderable.is_none() {
            return;
        }
        let wall_decoration = WallDecoration {
            x: x * 128 + 64 + offset_x,
            y: y * 128 + 64 + offset_y,
            z: draw_height,
            config_bits: face_bits,
            face,
            renderable,
            uid,
            obj_conf,
        };
        for _z in (0..=z).rev() {
            self.ensure_tile(_z, x, y);
        }
        let dest = self.idx(z, x, y);
        self.tile_array[dest].as_mut().unwrap().wall_decoration = Some(Box::new(wall_decoration));
    }

    pub fn add_ground_decoration(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        draw_height: i32,
        uid: i32,
        renderable: Option<Animable>,
        obj_conf: i8,
    ) {
        if renderable.is_none() {
            return;
        }
        let ground_decoration = GroundDecoration {
            x: x * 128 + 64,
            y: y * 128 + 64,
            z: draw_height,
            renderable,
            uid,
            obj_conf,
        };
        self.ensure_tile(z, x, y);
        let dest = self.idx(z, x, y);
        self.tile_array[dest].as_mut().unwrap().ground_decoration = Some(Box::new(ground_decoration));
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_ground_item_tile(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        draw_height: i32,
        uid: i32,
        first_ground_item: Option<Animable>,
        second_ground_item: Option<Animable>,
        third_ground_item: Option<Animable>,
    ) {
        let mut an_int_52 = 0;
        let idx = self.idx(z, x, y);
        if let Some(Some(tile)) = self.tile_array.get(idx) {
            for e in 0..tile.entity_count as usize {
                if let Some(entity) = &tile.interactive_objects[e] {
                    if let Some(model) = entity
                        .borrow()
                        .renderable
                        .as_ref()
                        .and_then(|r| r.as_static_model())
                    {
                        if model.an_int_1654 > an_int_52 {
                            an_int_52 = model.an_int_1654;
                        }
                    }
                }
            }
        }
        self.ensure_tile(z, x, y);
        self.tile_array[idx].as_mut().unwrap().ground_item_tile = Some(Box::new(GroundItemTile {
            x: x * 128 + 64,
            y: y * 128 + 64,
            z: draw_height,
            first_ground_item,
            second_ground_item,
            third_ground_item,
            uid,
            an_int_52,
        }));
    }

    pub fn remove_ground_item_tile(&mut self, x: i32, y: i32, z: i32) {
        let idx = self.idx(z, x, y);
        if let Some(Some(tile)) = self.tile_array.get_mut(idx) {
            tile.ground_item_tile = None;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn add_entity_c(
        &mut self,
        min_x: i32,
        min_y: i32,
        z: i32,
        world_x: i32,
        world_y: i32,
        world_z: i32,
        rotation: i32,
        tile_width: i32,
        tile_height: i32,
        uid: i32,
        renderable: Option<Animable>,
        is_dynamic: bool,
        obj_conf: i8,
    ) -> bool {
        for x in min_x..min_x + tile_height {
            for y in min_y..min_y + tile_width {
                if x < 0 || y < 0 || x >= self.map_size_x || y >= self.map_size_y {
                    return false;
                }
                if let Some(tile) = self.tile_at(z, x, y) {
                    if tile.entity_count >= 5 {
                        return false;
                    }
                }
            }
        }

        let entity = InteractiveObject {
            z,
            world_z,
            world_x,
            world_y,
            renderable,
            rotation,
            tile_left: min_x,
            tile_top: min_y,
            tile_right: (min_x + tile_height) - 1,
            tile_bottom: (min_y + tile_width) - 1,
            an_int_527: 0,
            an_int_528: 0,
            uid,
            obj_conf,
        };
        // Entity shared (not copied) across every tile slot it occupies.
        let entity = std::rc::Rc::new(std::cell::RefCell::new(entity));

        for x in min_x..min_x + tile_height {
            for y in min_y..min_y + tile_width {
                let mut size = 0;
                if x > min_x {
                    size += 0b0001;
                }
                if x < (min_x + tile_height) - 1 {
                    size += 0b0100;
                }
                if y > min_y {
                    size += 0b1000;
                }
                if y < (min_y + tile_width) - 1 {
                    size += 0b0010;
                }

                for _z in (0..=z).rev() {
                    self.ensure_tile(_z, x, y);
                }

                let dest = self.idx(z, x, y);
                let tile = self.tile_array[dest].as_mut().unwrap();
                let count = tile.entity_count as usize;
                tile.interactive_objects[count] = Some(std::rc::Rc::clone(&entity));
                tile.interactive_objects_size[count] = size;
                tile.interactive_objects_size_or |= size;
                tile.entity_count += 1;
            }
        }

        if is_dynamic {
            self.interactive_object_cache.push(entity);
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_entity_b(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        world_z: i32,
        rotation: i32,
        tile_width: i32,
        tile_height: i32,
        uid: i32,
        renderable: Option<Animable>,
        obj_conf: i8,
    ) -> bool {
        if renderable.is_none() {
            return true;
        }
        let world_x = x * 128 + 64 * tile_height;
        let world_y = y * 128 + 64 * tile_width;
        self.add_entity_c(
            x,
            y,
            z,
            world_x,
            world_y,
            world_z,
            rotation,
            tile_width,
            tile_height,
            uid,
            renderable,
            false,
            obj_conf,
        )
    }

    pub fn add_entity_local_bounds(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        world_x: i32,
        world_y: i32,
        world_z: i32,
        rotation: i32,
        tile_width: i32,
        tile_height: i32,
        renderable: Option<Animable>,
        uid: i32,
    ) -> bool {
        if renderable.is_none() {
            return true;
        }
        self.add_entity_c(
            x,
            y,
            z,
            world_x,
            world_y,
            world_z,
            rotation,
            (tile_width - y) + 1,
            (tile_height - x) + 1,
            uid,
            renderable,
            true,
            0,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_entity(
        &mut self,
        z: i32,
        world_x: i32,
        world_y: i32,
        world_z: i32,
        yaw: i32,
        renderable: Option<Animable>,
        uid: i32,
        delta: i32,
        account_for_yaw: bool,
    ) -> bool {
        if renderable.is_none() {
            return true;
        }
        let mut min_x = world_x - delta;
        let mut min_y = world_y - delta;
        let mut max_x = world_x + delta;
        let mut max_y = world_y + delta;
        if account_for_yaw {
            if yaw > 640 && yaw < 1408 {
                max_y += 128;
            }
            if yaw > 1152 && yaw < 1920 {
                max_x += 128;
            }
            if yaw > 1664 || yaw < 384 {
                min_y -= 128;
            }
            if yaw > 128 && yaw < 896 {
                min_x -= 128;
            }
        }
        min_x /= 128;
        min_y /= 128;
        max_x /= 128;
        max_y /= 128;
        self.add_entity_c(
            min_x,
            min_y,
            z,
            world_x,
            world_y,
            world_z,
            yaw,
            (max_y - min_y) + 1,
            (max_x - min_x) + 1,
            uid,
            renderable,
            true,
            0,
        )
    }

    pub fn displace_wall_decoration(&mut self, y: i32, displacement: i32, x: i32, z: i32) {
        let i = self.idx(z, x, y);
        let Some(tile) = self.tile_array[i].as_mut() else {
            return;
        };
        if let Some(wall_decoration) = tile.wall_decoration.as_mut() {
            let abs_x = x * 128 + 64;
            let abs_y = y * 128 + 64;
            wall_decoration.x = abs_x + ((wall_decoration.x - abs_x) * displacement) / 16;
            wall_decoration.y = abs_y + ((wall_decoration.y - abs_y) * displacement) / 16;
        }
    }

    pub fn get_config(&self, uid: i32, x: i32, y: i32, z: i32) -> i32 {
        let Some(tile) = self.tile_at(z, x, y) else {
            return -1;
        };
        if let Some(wall) = &tile.wall {
            if wall.uid == uid {
                return (wall.obj_conf as i32) & 0xff;
            }
        }
        if let Some(wall_decoration) = &tile.wall_decoration {
            if wall_decoration.uid == uid {
                return (wall_decoration.obj_conf as i32) & 0xff;
            }
        }
        if let Some(ground_decoration) = &tile.ground_decoration {
            if ground_decoration.uid == uid {
                return (ground_decoration.obj_conf as i32) & 0xff;
            }
        }
        for e in 0..tile.entity_count as usize {
            if let Some(entity) = &tile.interactive_objects[e] {
                let entity = entity.borrow();
                if entity.uid == uid {
                    return (entity.obj_conf as i32) & 0xff;
                }
            }
        }
        -1
    }

    pub fn get_ground_decoration_hash(&self, x: i32, y: i32, z: i32) -> i32 {
        self.tile_at(z, x, y)
            .as_ref()
            .and_then(|t| t.ground_decoration.as_ref())
            .map_or(0, |gd| gd.uid)
    }

    pub fn get_interactible_object_hash(&self, x: i32, y: i32, z: i32) -> i32 {
        let Some(tile) = self.tile_at(z, x, y) else {
            return 0;
        };
        for e in 0..tile.entity_count as usize {
            if let Some(entity) = &tile.interactive_objects[e] {
                let entity = entity.borrow();
                if (entity.uid >> 29 & 3) == 2 && entity.tile_left == x && entity.tile_top == y {
                    return entity.uid;
                }
            }
        }
        0
    }

    pub fn get_wall_object_hash(&self, x: i32, y: i32, z: i32) -> i32 {
        self.tile_at(z, x, y)
            .as_ref()
            .and_then(|t| t.wall.as_ref())
            .map_or(0, |wall| wall.uid)
    }

    pub fn get_wall_decoration_hash(&self, x: i32, y: i32, z: i32) -> i32 {
        self.tile_at(z, x, y)
            .as_ref()
            .and_then(|t| t.wall_decoration.as_ref())
            .map_or(0, |wd| wd.uid)
    }

    pub fn remove_ground_decoration(&mut self, x: i32, y: i32, z: i32) {
        let idx = self.idx(z, x, y);
        if let Some(Some(tile)) = self.tile_array.get_mut(idx) {
            tile.ground_decoration = None;
        }
    }

    pub fn remove_wall_decoration(&mut self, x: i32, y: i32, z: i32) {
        let idx = self.idx(z, x, y);
        if let Some(Some(tile)) = self.tile_array.get_mut(idx) {
            tile.wall_decoration = None;
        }
    }

    pub fn remove_wall_object(&mut self, x: i32, y: i32, z: i32) {
        let idx = self.idx(z, x, y);
        if let Some(Some(tile)) = self.tile_array.get_mut(idx) {
            tile.wall = None;
        }
    }

    pub fn remove_interactive_object(&mut self, x: i32, y: i32, z: i32) {
        let idx = self.idx(z, x, y);
        let Some(Some(tile)) = self.tile_array.get(idx) else {
            return;
        };
        let mut target = None;
        for e in 0..tile.entity_count as usize {
            if let Some(entity) = &tile.interactive_objects[e] {
                let b = entity.borrow();
                if (b.uid >> 29 & 3) == 2 && b.tile_left == x && b.tile_top == y {
                    target = Some(entity.clone());
                    break;
                }
            }
        }
        if let Some(entity) = target {
            self.remove_entity(&entity);
        }
    }

    pub fn get_wall_object(&self, x: i32, y: i32, z: i32) -> Option<Wall> {
        self.tile_at(z, x, y).as_ref()?.wall.as_deref().cloned()
    }

    pub fn get_wall_decoration(&self, x: i32, y: i32, z: i32) -> Option<WallDecoration> {
        self.tile_at(z, x, y).as_ref()?.wall_decoration.as_deref().cloned()
    }

    pub fn get_ground_decoration(&self, x: i32, y: i32, z: i32) -> Option<GroundDecoration> {
        self.tile_at(z, x, y).as_ref()?.ground_decoration.as_deref().cloned()
    }

    pub fn set_wall_primary(&mut self, x: i32, y: i32, z: i32, renderable: Option<Animable>) {
        let idx = self.idx(z, x, y);
        if let Some(Some(tile)) = self.tile_array.get_mut(idx) {
            if let Some(wall) = tile.wall.as_mut() {
                wall.primary = renderable;
            }
        }
    }

    pub fn set_wall_secondary(&mut self, x: i32, y: i32, z: i32, renderable: Option<Animable>) {
        let idx = self.idx(z, x, y);
        if let Some(Some(tile)) = self.tile_array.get_mut(idx) {
            if let Some(wall) = tile.wall.as_mut() {
                wall.secondary = renderable;
            }
        }
    }

    pub fn set_wall_decoration_renderable(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        renderable: Option<Animable>,
    ) {
        let idx = self.idx(z, x, y);
        if let Some(Some(tile)) = self.tile_array.get_mut(idx) {
            if let Some(wall_decoration) = tile.wall_decoration.as_mut() {
                wall_decoration.renderable = renderable;
            }
        }
    }

    pub fn set_ground_decoration_renderable(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        renderable: Option<Animable>,
    ) {
        let idx = self.idx(z, x, y);
        if let Some(Some(tile)) = self.tile_array.get_mut(idx) {
            if let Some(ground_decoration) = tile.ground_decoration.as_mut() {
                ground_decoration.renderable = renderable;
            }
        }
    }

    pub fn get_interactive_object(&self, x: i32, y: i32, z: i32) -> Option<SharedEntity> {
        let tile = self.tile_at(z, x, y).as_ref()?;
        for e in 0..tile.entity_count as usize {
            let entity = tile.interactive_objects[e].as_ref().unwrap();
            let (uid, tile_left, tile_top) = {
                let e = entity.borrow();
                (e.uid, e.tile_left, e.tile_top)
            };
            if (uid >> 29 & 3) == 2 && tile_left == x && tile_top == y {
                return Some(std::rc::Rc::clone(entity));
            }
        }
        None
    }

    pub fn draw_minimap_tile(
        &self,
        x: i32,
        y: i32,
        z: i32,
        pixels: &mut [i32],
        mut pixel_pointer: usize,
    ) {
        const SCAN_LENGTH: usize = 512;
        let Some(tile) = self.tile_at(z, x, y) else {
            return;
        };
        if let Some(plain_tile) = &tile.plain_tile {
            let colour_rgb = plain_tile.colour_rgb;
            if colour_rgb == 0 {
                return;
            }
            for _ in 0..4 {
                pixels[pixel_pointer] = colour_rgb;
                pixels[pixel_pointer + 1] = colour_rgb;
                pixels[pixel_pointer + 2] = colour_rgb;
                pixels[pixel_pointer + 3] = colour_rgb;
                pixel_pointer += SCAN_LENGTH;
            }
            return;
        }
        let Some(shaped_tile) = &tile.shaped_tile else {
            return;
        };
        let shape_points = TILE_SHAPE_POINTS[shaped_tile.shape as usize];
        let shape_indices = TILE_SHAPE_INDICES[shaped_tile.rotation as usize];
        let underlay_rgb = shaped_tile.underlay_rgb;
        let overlay_rgb = shaped_tile.overlay_rgb;
        let mut shape_pointer = 0;
        if underlay_rgb != 0 {
            for _ in 0..4 {
                for offset in 0..4 {
                    pixels[pixel_pointer + offset] =
                        if shape_points[shape_indices[shape_pointer] as usize] != 0 {
                            overlay_rgb
                        } else {
                            underlay_rgb
                        };
                    shape_pointer += 1;
                }
                pixel_pointer += SCAN_LENGTH;
            }
            return;
        }
        for _ in 0..4 {
            for offset in 0..4 {
                if shape_points[shape_indices[shape_pointer] as usize] != 0 {
                    pixels[pixel_pointer + offset] = overlay_rgb;
                }
                shape_pointer += 1;
            }
            pixel_pointer += SCAN_LENGTH;
        }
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
        self.interactive_object_cache.clear();
    }

    fn is_tile_occluded(
        &mut self,
        vertex_heights: &[Vec<Vec<i32>>],
        x: i32,
        y: i32,
        z: i32,
    ) -> bool {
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
        let occluded = self.is_point_occluded(
            world_x + 1,
            world_y + 1,
            vertex_heights[z as usize][x as usize][y as usize],
        ) && self.is_point_occluded(
            (world_x + 128) - 1,
            world_y + 1,
            vertex_heights[z as usize][(x + 1) as usize][y as usize],
        ) && self.is_point_occluded(
            (world_x + 128) - 1,
            (world_y + 128) - 1,
            vertex_heights[z as usize][(x + 1) as usize][(y + 1) as usize],
        ) && self.is_point_occluded(
            world_x + 1,
            (world_y + 128) - 1,
            vertex_heights[z as usize][x as usize][(y + 1) as usize],
        );
        self.an_int_array_array_array_445[idx] = if occluded {
            self.an_int_448
        } else {
            -self.an_int_448
        };
        occluded
    }

    // Dead code in this port - only called with a real `Tile.wall`, which is always None.
    fn is_wall_occluded(
        &mut self,
        vertex_heights: &[Vec<Vec<i32>>],
        x: i32,
        y: i32,
        z: i32,
        wall_type: i32,
    ) -> bool {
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
                return self.is_point_occluded(pos_x, pos_y, z2)
                    && self.is_point_occluded(pos_x, pos_y + 128, z2);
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
                return self.is_point_occluded(pos_x, pos_y + 128, z2)
                    && self.is_point_occluded(pos_x + 128, pos_y + 128, z2);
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
                return self.is_point_occluded(pos_x + 128, pos_y, z2)
                    && self.is_point_occluded(pos_x + 128, pos_y + 128, z2);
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
                return self.is_point_occluded(pos_x, pos_y, z2)
                    && self.is_point_occluded(pos_x + 128, pos_y, z2);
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

    // Dead code in this port.
    fn is_wall_decoration_occluded(
        &mut self,
        vertex_heights: &[Vec<Vec<i32>>],
        z: i32,
        x: i32,
        y: i32,
        offset_z: i32,
    ) -> bool {
        if !self.is_tile_occluded(vertex_heights, x, y, z) {
            return false;
        }
        let _x = x << 7;
        let _y = y << 7;
        self.is_point_occluded(
            _x + 1,
            _y + 1,
            vertex_heights[z as usize][x as usize][y as usize] - offset_z,
        ) && self.is_point_occluded(
            (_x + 128) - 1,
            _y + 1,
            vertex_heights[z as usize][(x + 1) as usize][y as usize] - offset_z,
        ) && self.is_point_occluded(
            (_x + 128) - 1,
            (_y + 128) - 1,
            vertex_heights[z as usize][(x + 1) as usize][(y + 1) as usize] - offset_z,
        ) && self.is_point_occluded(
            _x + 1,
            (_y + 128) - 1,
            vertex_heights[z as usize][x as usize][(y + 1) as usize] - offset_z,
        )
    }

    // Dead code in this port - nothing constructs a real `InteractiveObject` yet.
    #[allow(clippy::too_many_arguments)]
    fn is_region_occluded(
        &mut self,
        vertex_heights: &[Vec<Vec<i32>>],
        minimum_x: i32,
        maximum_x: i32,
        minimum_y: i32,
        maximum_y: i32,
        z: i32,
        offset_z: i32,
    ) -> bool {
        if minimum_x == maximum_x && minimum_y == maximum_y {
            if !self.is_tile_occluded(vertex_heights, minimum_x, minimum_y, z) {
                return false;
            }
            let _x = minimum_x << 7;
            let _y = minimum_y << 7;
            return self.is_point_occluded(
                _x + 1,
                _y + 1,
                vertex_heights[z as usize][minimum_x as usize][minimum_y as usize] - offset_z,
            ) && self.is_point_occluded(
                (_x + 128) - 1,
                _y + 1,
                vertex_heights[z as usize][(minimum_x + 1) as usize][minimum_y as usize] - offset_z,
            ) && self.is_point_occluded(
                (_x + 128) - 1,
                (_y + 128) - 1,
                vertex_heights[z as usize][(minimum_x + 1) as usize][(minimum_y + 1) as usize]
                    - offset_z,
            ) && self.is_point_occluded(
                _x + 1,
                (_y + 128) - 1,
                vertex_heights[z as usize][minimum_x as usize][(minimum_y + 1) as usize] - offset_z,
            );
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

    fn is_point_occluded(&self, x: i32, y: i32, z: i32) -> bool {
        let clusters = &self.culling_clusters[self.plane as usize];
        for &c in &self.processed_culling_clusters {
            let cluster = &clusters[c];
            match cluster.tile_distance_enum {
                1 => {
                    let i1 = cluster.world_start_x - x;
                    if i1 > 0 {
                        let j2 = cluster.world_start_y
                            + (cluster.world_distance_from_camera_start_y * i1 >> 8);
                        let k3 = cluster.world_end_y
                            + (cluster.world_distance_from_camera_end_y * i1 >> 8);
                        let l4 = cluster.world_end_z
                            + (cluster.world_distance_from_camera_start_z * i1 >> 8);
                        let i6 = cluster.world_start_z
                            + (cluster.world_distance_from_camera_end_z * i1 >> 8);
                        if y >= j2 && y <= k3 && z >= l4 && z <= i6 {
                            return true;
                        }
                    }
                }
                2 => {
                    let j1 = x - cluster.world_start_x;
                    if j1 > 0 {
                        let k2 = cluster.world_start_y
                            + (cluster.world_distance_from_camera_start_y * j1 >> 8);
                        let l3 = cluster.world_end_y
                            + (cluster.world_distance_from_camera_end_y * j1 >> 8);
                        let i5 = cluster.world_end_z
                            + (cluster.world_distance_from_camera_start_z * j1 >> 8);
                        let j6 = cluster.world_start_z
                            + (cluster.world_distance_from_camera_end_z * j1 >> 8);
                        if y >= k2 && y <= l3 && z >= i5 && z <= j6 {
                            return true;
                        }
                    }
                }
                3 => {
                    let k1 = cluster.world_start_y - y;
                    if k1 > 0 {
                        let l2 = cluster.world_start_x
                            + (cluster.world_distance_from_camera_start_x * k1 >> 8);
                        let i4 = cluster.world_end_x
                            + (cluster.world_distance_from_camera_end_x * k1 >> 8);
                        let j5 = cluster.world_end_z
                            + (cluster.world_distance_from_camera_start_z * k1 >> 8);
                        let k6 = cluster.world_start_z
                            + (cluster.world_distance_from_camera_end_z * k1 >> 8);
                        if x >= l2 && x <= i4 && z >= j5 && z <= k6 {
                            return true;
                        }
                    }
                }
                4 => {
                    let l1 = y - cluster.world_start_y;
                    if l1 > 0 {
                        let i3 = cluster.world_start_x
                            + (cluster.world_distance_from_camera_start_x * l1 >> 8);
                        let j4 = cluster.world_end_x
                            + (cluster.world_distance_from_camera_end_x * l1 >> 8);
                        let k5 = cluster.world_end_z
                            + (cluster.world_distance_from_camera_start_z * l1 >> 8);
                        let l6 = cluster.world_start_z
                            + (cluster.world_distance_from_camera_end_z * l1 >> 8);
                        if x >= i3 && x <= j4 && z >= k5 && z <= l6 {
                            return true;
                        }
                    }
                }
                5 => {
                    let i2 = z - cluster.world_end_z;
                    if i2 > 0 {
                        let j3 = cluster.world_start_x
                            + (cluster.world_distance_from_camera_start_x * i2 >> 8);
                        let k4 = cluster.world_end_x
                            + (cluster.world_distance_from_camera_end_x * i2 >> 8);
                        let l5 = cluster.world_start_y
                            + (cluster.world_distance_from_camera_start_y * i2 >> 8);
                        let i7 = cluster.world_end_y
                            + (cluster.world_distance_from_camera_end_y * i2 >> 8);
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
                let distance_from_camera_start_x =
                    (cluster.tile_start_x - self.camera_position_tile_x) + crate::config::BASE_DRAW_DISTANCE;
                if distance_from_camera_start_x < 0 || distance_from_camera_start_x > crate::config::BASE_DRAW_DISTANCE * 2 {
                    continue;
                }
                let mut distance_from_camera_start_y =
                    (cluster.tile_start_y - self.camera_position_tile_y) + crate::config::BASE_DRAW_DISTANCE;
                if distance_from_camera_start_y < 0 {
                    distance_from_camera_start_y = 0;
                }
                let mut distance_from_camera_end_y =
                    (cluster.tile_end_y - self.camera_position_tile_y) + crate::config::BASE_DRAW_DISTANCE;
                if distance_from_camera_end_y > crate::config::BASE_DRAW_DISTANCE * 2 {
                    distance_from_camera_end_y = crate::config::BASE_DRAW_DISTANCE * 2;
                }
                let mut visible = false;
                while distance_from_camera_start_y <= distance_from_camera_end_y {
                    if self.tile_visible(
                        self.tile_visibility_map_offset / 32,
                        self.tile_visibility_map_offset % 32,
                        distance_from_camera_start_x,
                        distance_from_camera_start_y,
                    ) {
                        visible = true;
                        break;
                    }
                    distance_from_camera_start_y += 1;
                }
                if !visible {
                    continue;
                }
                let mut real_distance_from_camera_start_x =
                    self.camera_pos_x - cluster.world_start_x;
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
                cluster.world_distance_from_camera_start_y =
                    (cluster.world_start_y - self.camera_pos_y << 8)
                        / real_distance_from_camera_start_x;
                cluster.world_distance_from_camera_end_y =
                    (cluster.world_end_y - self.camera_pos_y << 8)
                        / real_distance_from_camera_start_x;
                cluster.world_distance_from_camera_start_z =
                    (cluster.world_end_z - self.camera_pos_z << 8)
                        / real_distance_from_camera_start_x;
                cluster.world_distance_from_camera_end_z =
                    (cluster.world_start_z - self.camera_pos_z << 8)
                        / real_distance_from_camera_start_x;
                self.culling_clusters[plane][c] = cluster;
                self.processed_culling_clusters.push(c);
                continue;
            }
            if cluster.search_mask == 2 {
                let distance_from_camera_start_y =
                    (cluster.tile_start_y - self.camera_position_tile_y) + crate::config::BASE_DRAW_DISTANCE;
                if distance_from_camera_start_y < 0 || distance_from_camera_start_y > crate::config::BASE_DRAW_DISTANCE * 2 {
                    continue;
                }
                let mut distance_from_camera_start_x =
                    (cluster.tile_start_x - self.camera_position_tile_x) + crate::config::BASE_DRAW_DISTANCE;
                if distance_from_camera_start_x < 0 {
                    distance_from_camera_start_x = 0;
                }
                let mut distance_from_camera_end_x =
                    (cluster.tile_end_x - self.camera_position_tile_x) + crate::config::BASE_DRAW_DISTANCE;
                if distance_from_camera_end_x > crate::config::BASE_DRAW_DISTANCE * 2 {
                    distance_from_camera_end_x = crate::config::BASE_DRAW_DISTANCE * 2;
                }
                let mut visible = false;
                while distance_from_camera_start_x <= distance_from_camera_end_x {
                    if self.tile_visible(
                        self.tile_visibility_map_offset / 32,
                        self.tile_visibility_map_offset % 32,
                        distance_from_camera_start_x,
                        distance_from_camera_start_y,
                    ) {
                        visible = true;
                        break;
                    }
                    distance_from_camera_start_x += 1;
                }
                if !visible {
                    continue;
                }
                let mut real_distance_from_camera_start_y =
                    self.camera_pos_y - cluster.world_start_y;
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
                cluster.world_distance_from_camera_start_x =
                    (cluster.world_start_x - self.camera_pos_x << 8)
                        / real_distance_from_camera_start_y;
                cluster.world_distance_from_camera_end_x =
                    (cluster.world_end_x - self.camera_pos_x << 8)
                        / real_distance_from_camera_start_y;
                cluster.world_distance_from_camera_start_z =
                    (cluster.world_end_z - self.camera_pos_z << 8)
                        / real_distance_from_camera_start_y;
                cluster.world_distance_from_camera_end_z =
                    (cluster.world_start_z - self.camera_pos_z << 8)
                        / real_distance_from_camera_start_y;
                self.culling_clusters[plane][c] = cluster;
                self.processed_culling_clusters.push(c);
            } else if cluster.search_mask == 4 {
                let real_distance_from_camera_start_z = cluster.world_end_z - self.camera_pos_z;
                if real_distance_from_camera_start_z > 128 {
                    let mut distance_from_camera_start_y =
                        (cluster.tile_start_y - self.camera_position_tile_y) + crate::config::BASE_DRAW_DISTANCE;
                    if distance_from_camera_start_y < 0 {
                        distance_from_camera_start_y = 0;
                    }
                    let mut distance_from_camera_end_y =
                        (cluster.tile_end_y - self.camera_position_tile_y) + crate::config::BASE_DRAW_DISTANCE;
                    if distance_from_camera_end_y > crate::config::BASE_DRAW_DISTANCE * 2 {
                        distance_from_camera_end_y = crate::config::BASE_DRAW_DISTANCE * 2;
                    }
                    if distance_from_camera_start_y <= distance_from_camera_end_y {
                        let mut distance_from_camera_start_x =
                            (cluster.tile_start_x - self.camera_position_tile_x) + crate::config::BASE_DRAW_DISTANCE;
                        if distance_from_camera_start_x < 0 {
                            distance_from_camera_start_x = 0;
                        }
                        let mut distance_from_camera_end_x =
                            (cluster.tile_end_x - self.camera_position_tile_x) + crate::config::BASE_DRAW_DISTANCE;
                        if distance_from_camera_end_x > crate::config::BASE_DRAW_DISTANCE * 2 {
                            distance_from_camera_end_x = crate::config::BASE_DRAW_DISTANCE * 2;
                        }
                        let mut visible = false;
                        'label0: for x in distance_from_camera_start_x..=distance_from_camera_end_x
                        {
                            for y in distance_from_camera_start_y..=distance_from_camera_end_y {
                                if !self.tile_visible(
                                    self.tile_visibility_map_offset / 32,
                                    self.tile_visibility_map_offset % 32,
                                    x,
                                    y,
                                ) {
                                    continue;
                                }
                                visible = true;
                                break 'label0;
                            }
                        }
                        if visible {
                            let mut cluster = cluster;
                            cluster.tile_distance_enum = 5;
                            cluster.world_distance_from_camera_start_x =
                                (cluster.world_start_x - self.camera_pos_x << 8)
                                    / real_distance_from_camera_start_z;
                            cluster.world_distance_from_camera_end_x =
                                (cluster.world_end_x - self.camera_pos_x << 8)
                                    / real_distance_from_camera_start_z;
                            cluster.world_distance_from_camera_start_y =
                                (cluster.world_start_y - self.camera_pos_y << 8)
                                    / real_distance_from_camera_start_z;
                            cluster.world_distance_from_camera_end_y =
                                (cluster.world_end_y - self.camera_pos_y << 8)
                                    / real_distance_from_camera_start_z;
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
        let mut z_a =
            vertex_heights[tile_z as usize][tile_x as usize][tile_y as usize] - self.camera_pos_z;
        let mut z_b = vertex_heights[tile_z as usize][(tile_x + 1) as usize][tile_y as usize]
            - self.camera_pos_z;
        let mut z_c = vertex_heights[tile_z as usize][(tile_x + 1) as usize][(tile_y + 1) as usize]
            - self.camera_pos_z;
        let mut z_d = vertex_heights[tile_z as usize][tile_x as usize][(tile_y + 1) as usize]
            - self.camera_pos_z;

        let origin = crate::gpu::camera_origin();
        let world = |x: i32, height: i32, y: i32| -> [f32; 3] {
            [
                x as f32 + origin[0],
                height as f32 + origin[1],
                y as f32 + origin[2],
            ]
        };
        let world_a = world(x_a, z_a, y_a);
        let world_b = world(x_b, z_b, y_b);
        let world_c = world(x_c, z_d, y_c);
        let world_d = world(x_d, z_c, y_d);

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

        let gpu_world_dcb = [world_d, world_c, world_b];
        let gpu_face_dcb = [
            [x_d as f64, z_c as f64, y_d as f64],
            [x_c as f64, z_d as f64, y_c as f64],
            [x_b as f64, z_b as f64, y_b as f64],
        ];
        let gpu_world_abc = [world_a, world_b, world_c];
        let gpu_face_abc = [
            [x_a as f64, z_a as f64, y_a as f64],
            [x_b as f64, z_b as f64, y_b as f64],
            [x_c as f64, z_c as f64, y_c as f64],
        ];

        if (screen_x_d - screen_x_c) * (screen_y_b - screen_y_c)
            - (screen_y_d - screen_y_c) * (screen_x_b - screen_x_c)
            > 0
        {
            rasterizer.restrict_edges = screen_x_d < 0
                || screen_x_c < 0
                || screen_x_b < 0
                || screen_x_d > drawing_area.center_x
                || screen_x_c > drawing_area.center_x
                || screen_x_b > drawing_area.center_x;
            if self.clicked
                && self.is_mouse_within_triangle(
                    self.click_x,
                    self.click_y,
                    screen_y_d,
                    screen_y_c,
                    screen_y_b,
                    screen_x_d,
                    screen_x_c,
                    screen_x_b,
                )
            {
                self.clicked_tile_x = tile_x;
                self.clicked_tile_y = tile_y;
            }
            if plain_tile.texture == -1 {
                if plain_tile.colour_d != 0xbc614e {
                    rasterizer.draw_shaded_triangle(
                        drawing_area,
                        screen_y_d,
                        screen_y_c,
                        screen_y_b,
                        screen_x_d,
                        screen_x_c,
                        screen_x_b,
                        plain_tile.colour_d,
                        plain_tile.colour_c,
                        plain_tile.colour_b,
                        gpu_world_dcb,
                    );
                }
            } else if !rasterizer.low_memory {
                let (tex_x_a, tex_x_b, tex_x_c, tex_z_a, tex_z_b, tex_z_c, tex_y_a, tex_y_b, tex_y_c) =
                    if plain_tile.flat {
                        (x_a, x_b, x_c, z_a, z_b, z_d, y_a, y_b, y_c)
                    } else {
                        (x_d, x_c, x_b, z_c, z_d, z_b, y_d, y_c, y_b)
                    };
                rasterizer.ensure_texture_loaded(plain_tile.texture as usize);
                rasterizer.draw_textured_triangle(
                    drawing_area,
                    screen_y_d,
                    screen_y_c,
                    screen_y_b,
                    screen_x_d,
                    screen_x_c,
                    screen_x_b,
                    plain_tile.colour_d,
                    plain_tile.colour_c,
                    plain_tile.colour_b,
                    tex_x_a,
                    tex_x_b,
                    tex_x_c,
                    tex_z_a,
                    tex_z_b,
                    tex_z_c,
                    tex_y_a,
                    tex_y_b,
                    tex_y_c,
                    plain_tile.texture as usize,
                    gpu_face_dcb,
                    gpu_world_dcb,
                );
            } else {
                let rgb = TEXTURE_RGB[plain_tile.texture as usize];
                rasterizer.draw_shaded_triangle(
                    drawing_area,
                    screen_y_d,
                    screen_y_c,
                    screen_y_b,
                    screen_x_d,
                    screen_x_c,
                    screen_x_b,
                    mix_colours(rgb, plain_tile.colour_d),
                    mix_colours(rgb, plain_tile.colour_c),
                    mix_colours(rgb, plain_tile.colour_b),
                    gpu_world_dcb,
                );
            }
        }
        if (screen_x_a - screen_x_b) * (screen_y_c - screen_y_b)
            - (screen_y_a - screen_y_b) * (screen_x_c - screen_x_b)
            > 0
        {
            rasterizer.restrict_edges = screen_x_a < 0
                || screen_x_b < 0
                || screen_x_c < 0
                || screen_x_a > drawing_area.center_x
                || screen_x_b > drawing_area.center_x
                || screen_x_c > drawing_area.center_x;
            if self.clicked
                && self.is_mouse_within_triangle(
                    self.click_x,
                    self.click_y,
                    screen_y_a,
                    screen_y_b,
                    screen_y_c,
                    screen_x_a,
                    screen_x_b,
                    screen_x_c,
                )
            {
                self.clicked_tile_x = tile_x;
                self.clicked_tile_y = tile_y;
            }
            if plain_tile.texture == -1 {
                if plain_tile.colour_a != 0xbc614e {
                    rasterizer.draw_shaded_triangle(
                        drawing_area,
                        screen_y_a,
                        screen_y_b,
                        screen_y_c,
                        screen_x_a,
                        screen_x_b,
                        screen_x_c,
                        plain_tile.colour_a,
                        plain_tile.colour_b,
                        plain_tile.colour_c,
                        gpu_world_abc,
                    );
                }
            } else if !rasterizer.low_memory {
                rasterizer.ensure_texture_loaded(plain_tile.texture as usize);
                rasterizer.draw_textured_triangle(
                    drawing_area,
                    screen_y_a,
                    screen_y_b,
                    screen_y_c,
                    screen_x_a,
                    screen_x_b,
                    screen_x_c,
                    plain_tile.colour_a,
                    plain_tile.colour_b,
                    plain_tile.colour_c,
                    x_a,
                    x_b,
                    x_c,
                    z_a,
                    z_b,
                    z_d,
                    y_a,
                    y_b,
                    y_c,
                    plain_tile.texture as usize,
                    gpu_face_abc,
                    gpu_world_abc,
                );
            } else {
                let rgb = TEXTURE_RGB[plain_tile.texture as usize];
                rasterizer.draw_shaded_triangle(
                    drawing_area,
                    screen_y_a,
                    screen_y_b,
                    screen_y_c,
                    screen_x_a,
                    screen_x_b,
                    screen_x_c,
                    mix_colours(rgb, plain_tile.colour_a),
                    mix_colours(rgb, plain_tile.colour_b),
                    mix_colours(rgb, plain_tile.colour_c),
                    gpu_world_abc,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_shaped_tile(
        &mut self,
        rasterizer: &mut crate::rasterizer::Rasterizer,
        drawing_area: &mut crate::gfx::DrawingArea,
        shaped_tile: &ShapedTile,
        tile_x: i32,
        tile_y: i32,
        sine_x: i32,
        cosine_x: i32,
        sine_y: i32,
        cosine_y: i32,
    ) {
        let vertex_count = shaped_tile.vertex_x.len();
        const MAX_TILE_VERTICES: usize = 16;
        let mut screen_x = [0i32; MAX_TILE_VERTICES];
        let mut screen_y = [0i32; MAX_TILE_VERTICES];
        let mut viewspace_x_all = [0i32; MAX_TILE_VERTICES];
        let mut viewspace_y_all = [0i32; MAX_TILE_VERTICES];
        let mut viewspace_z_all = [0i32; MAX_TILE_VERTICES];
        let mut world_all = [[0.0f32; 3]; MAX_TILE_VERTICES];
        if vertex_count > MAX_TILE_VERTICES {
            return;
        }
        for triangle in 0..vertex_count {
            world_all[triangle] = [
                shaped_tile.vertex_x[triangle] as f32,
                shaped_tile.vertex_y[triangle] as f32,
                shaped_tile.vertex_z[triangle] as f32,
            ];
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
            viewspace_x_all[triangle] = viewspace_x;
            viewspace_y_all[triangle] = viewspace_y;
            viewspace_z_all[triangle] = viewspace_z;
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
            if (screen_x_a - screen_x_b) * (screen_y_c - screen_y_b)
                - (screen_y_a - screen_y_b) * (screen_x_c - screen_x_b)
                > 0
            {
                rasterizer.restrict_edges = screen_x_a < 0
                    || screen_x_b < 0
                    || screen_x_c < 0
                    || screen_x_a > drawing_area.center_x
                    || screen_x_b > drawing_area.center_x
                    || screen_x_c > drawing_area.center_x;
                if self.clicked
                    && self.is_mouse_within_triangle(
                        self.click_x,
                        self.click_y,
                        screen_y_a,
                        screen_y_b,
                        screen_y_c,
                        screen_x_a,
                        screen_x_b,
                        screen_x_c,
                    )
                {
                    self.clicked_tile_x = tile_x;
                    self.clicked_tile_y = tile_y;
                }
                let texture = shaped_tile
                    .triangle_texture
                    .as_ref()
                    .map(|t| t[triangle])
                    .unwrap_or(-1);
                let gpu_world = [world_all[a], world_all[b], world_all[c]];
                if texture == -1 {
                    if shaped_tile.triangle_hsl_a[triangle] != 0xbc614e {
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
                            gpu_world,
                        );
                    }
                } else if !rasterizer.low_memory {
                    let (va, vb, vc) = if shaped_tile.flat { (0, 1, 3) } else { (a, b, c) };
                    rasterizer.ensure_texture_loaded(texture as usize);
                    let gpu_face = [
                        [
                            viewspace_x_all[a] as f64,
                            viewspace_y_all[a] as f64,
                            viewspace_z_all[a] as f64,
                        ],
                        [
                            viewspace_x_all[b] as f64,
                            viewspace_y_all[b] as f64,
                            viewspace_z_all[b] as f64,
                        ],
                        [
                            viewspace_x_all[c] as f64,
                            viewspace_y_all[c] as f64,
                            viewspace_z_all[c] as f64,
                        ],
                    ];
                    rasterizer.draw_textured_triangle(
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
                        viewspace_x_all[va],
                        viewspace_x_all[vb],
                        viewspace_x_all[vc],
                        viewspace_y_all[va],
                        viewspace_y_all[vb],
                        viewspace_y_all[vc],
                        viewspace_z_all[va],
                        viewspace_z_all[vb],
                        viewspace_z_all[vc],
                        texture as usize,
                        gpu_face,
                        gpu_world,
                    );
                } else {
                    let rgb = TEXTURE_RGB[texture as usize];
                    rasterizer.draw_shaded_triangle(
                        drawing_area,
                        screen_y_a,
                        screen_y_b,
                        screen_y_c,
                        screen_x_a,
                        screen_x_b,
                        screen_x_c,
                        mix_colours(rgb, shaped_tile.triangle_hsl_a[triangle]),
                        mix_colours(rgb, shaped_tile.triangle_hsl_b[triangle]),
                        mix_colours(rgb, shaped_tile.triangle_hsl_c[triangle]),
                        gpu_world,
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
            let tile = PlainTile::new(
                underlay_sw,
                underlay_se,
                underlay_nw,
                underlay_ne,
                underlay_minimap_colour,
                -1,
                false,
            );
            for z in (0..=plane).rev() {
                self.ensure_tile(z, x, y);
            }
            let dest = self.idx(plane, x, y);
            self.tile_array[dest].as_mut().unwrap().plain_tile = Some(tile);
            return;
        }
        if clipping_path == 1 {
            let flat = height_sw == height_se && height_sw == height_ne && height_sw == height_nw;
            let tile = PlainTile::new(
                overlay_sw,
                overlay_se,
                overlay_nw,
                overlay_ne,
                overlay_minimap_colour,
                texture_id,
                flat,
            );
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
        self.tile_array[dest].as_mut().unwrap().shaped_tile = Some(std::rc::Rc::new(tile));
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

    pub fn request_2d_trace(&mut self, x: i32, y: i32) {
        self.clicked = true;
        self.click_x = x;
        self.click_y = y;
        self.clicked_tile_x = -1;
        self.clicked_tile_y = -1;
    }

    pub fn update_cursor_position(&mut self, mouse_x: i32, mouse_y: i32) {
        self.cursor_x = mouse_x - 4;
        self.cursor_y = mouse_y - 4;
    }

    // Java's `aBoolean1684` is unconditionally true every frame.
    fn pick_request(&self) -> Option<PickRequest> {
        Some(PickRequest {
            cursor_x: self.cursor_x,
            cursor_y: self.cursor_y,
        })
    }

    fn collect_pick(&mut self, hit: Option<i32>) {
        if let Some(uid) = hit {
            self.pick_resource_ids.push(uid);
        }
    }

    pub fn clicked_tile(&self) -> Option<(i32, i32)> {
        (self.clicked_tile_x >= 0 && self.clicked_tile_y >= 0)
            .then_some((self.clicked_tile_x, self.clicked_tile_y))
    }

    pub fn consume_clicked_tile(&mut self) -> Option<(i32, i32)> {
        let tile = self.clicked_tile();
        self.clicked_tile_x = -1;
        self.clicked_tile_y = -1;
        tile
    }

    pub fn pick_resource_ids(&self) -> &[i32] {
        &self.pick_resource_ids
    }

    #[allow(clippy::too_many_arguments)]
    fn is_mouse_within_triangle(
        &self,
        mouse_x: i32,
        mouse_y: i32,
        point_a_y: i32,
        point_b_y: i32,
        point_c_y: i32,
        point_a_x: i32,
        point_b_x: i32,
        point_c_x: i32,
    ) -> bool {
        if mouse_y < point_a_y && mouse_y < point_b_y && mouse_y < point_c_y {
            return false;
        }
        if mouse_y > point_a_y && mouse_y > point_b_y && mouse_y > point_c_y {
            return false;
        }
        if mouse_x < point_a_x && mouse_x < point_b_x && mouse_x < point_c_x {
            return false;
        }
        if mouse_x > point_a_x && mouse_x > point_b_x && mouse_x > point_c_x {
            return false;
        }
        let b1 = (mouse_y - point_a_y) * (point_b_x - point_a_x)
            - (mouse_x - point_a_x) * (point_b_y - point_a_y);
        let b2 = (mouse_y - point_c_y) * (point_a_x - point_c_x)
            - (mouse_x - point_c_x) * (point_a_y - point_c_y);
        let b3 = (mouse_y - point_b_y) * (point_c_x - point_b_x)
            - (mouse_x - point_b_x) * (point_c_y - point_b_y);
        b1 * b3 > 0 && b3 * b2 > 0
    }

    fn method306(&mut self, model: &mut Model, x: i32, y: i32, z: i32) {
        if x < self.map_size_x {
            self.merge_ground_decoration_neighbor(model, z, x + 1, y, 128, 0, 0);
        }
        if y < self.map_size_x {
            self.merge_ground_decoration_neighbor(model, z, x, y + 1, 0, 0, 128);
        }
        if x < self.map_size_x && y < self.map_size_y {
            self.merge_ground_decoration_neighbor(model, z, x + 1, y + 1, 128, 0, 128);
        }
        if x < self.map_size_x && y > 0 {
            self.merge_ground_decoration_neighbor(model, z, x + 1, y - 1, 128, 0, -128);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn merge_ground_decoration_neighbor(
        &mut self,
        model: &mut Model,
        z: i32,
        x: i32,
        y: i32,
        pos_x: i32,
        pos_y: i32,
        pos_z: i32,
    ) {
        if x < 0 || x >= self.map_size_x || y < 0 || y >= self.map_size_y {
            return;
        }
        let idx = self.idx(z, x, y);
        let Some(Some(tile)) = self.tile_array.get(idx) else {
            return;
        };
        let has_normals = tile
            .ground_decoration
            .as_ref()
            .and_then(|gd| gd.renderable.as_ref())
            .and_then(|r| r.as_static_model())
            .map(|m| m.has_vertex_normals())
            .unwrap_or(false);
        if !has_normals {
            return;
        }
        let mut renderable = self.tile_array[idx]
            .as_mut()
            .unwrap()
            .ground_decoration
            .as_mut()
            .unwrap()
            .renderable
            .take()
            .unwrap();
        {
            let second_model = renderable.as_static_model_mut().unwrap();
            model.merge_normals(
                second_model,
                pos_x,
                pos_y,
                pos_z,
                true,
                &mut self.an_int_array_486,
                &mut self.an_int_array_487,
                &mut self.an_int_488,
            );
        }
        self.tile_array[idx]
            .as_mut()
            .unwrap()
            .ground_decoration
            .as_mut()
            .unwrap()
            .renderable = Some(renderable);
    }

    #[allow(clippy::too_many_arguments)]
    fn method307(
        &mut self,
        vertex_heights: &[Vec<Vec<i32>>],
        z: i32,
        j: i32,
        k: i32,
        x: i32,
        y: i32,
        model: &mut Model,
    ) {
        let mut flag = true;
        let mut position_x = x;
        let position2_x = x + j;
        let position_y = y - 1;
        let position2_y = y + k;
        for zz in z..=z + 1 {
            if zz == self.map_size_z {
                continue;
            }
            for xx in position_x..=position2_x {
                if xx < 0 || xx >= self.map_size_x {
                    continue;
                }
                for yy in position_y..=position2_y {
                    if yy < 0 || yy >= self.map_size_y {
                        continue;
                    }
                    if !(!flag || xx >= position2_x || yy >= position2_y || (yy < y && xx != x)) {
                        continue;
                    }
                    let idx = self.idx(zz, xx, yy);
                    if self.tile_array[idx].is_none() {
                        continue;
                    }

                    let i3 = (vertex_heights[zz as usize][xx as usize][yy as usize]
                        + vertex_heights[zz as usize][(xx + 1) as usize][yy as usize]
                        + vertex_heights[zz as usize][xx as usize][(yy + 1) as usize]
                        + vertex_heights[zz as usize][(xx + 1) as usize][(yy + 1) as usize])
                        / 4
                        - (vertex_heights[z as usize][x as usize][y as usize]
                            + vertex_heights[z as usize][(x + 1) as usize][y as usize]
                            + vertex_heights[z as usize][x as usize][(y + 1) as usize]
                            + vertex_heights[z as usize][(x + 1) as usize][(y + 1) as usize])
                            / 4;
                    let pos_x = (xx - x) * 128 + (1 - j) * 64;
                    let pos_z = (yy - y) * 128 + (1 - k) * 64;

                    let (has_primary, has_secondary) = {
                        let tile = self.tile_array[idx].as_ref().unwrap();
                        let p = tile
                            .wall
                            .as_ref()
                            .and_then(|w| w.primary.as_ref())
                            .and_then(|a| a.as_static_model())
                            .map(|m| m.has_vertex_normals())
                            .unwrap_or(false);
                        let s = tile
                            .wall
                            .as_ref()
                            .and_then(|w| w.secondary.as_ref())
                            .and_then(|a| a.as_static_model())
                            .map(|m| m.has_vertex_normals())
                            .unwrap_or(false);
                        (p, s)
                    };
                    if has_primary {
                        let mut primary = self.tile_array[idx]
                            .as_mut()
                            .unwrap()
                            .wall
                            .as_mut()
                            .unwrap()
                            .primary
                            .take()
                            .unwrap();
                        {
                            let second_model = primary.as_static_model_mut().unwrap();
                            model.merge_normals(
                                second_model,
                                pos_x,
                                i3,
                                pos_z,
                                flag,
                                &mut self.an_int_array_486,
                                &mut self.an_int_array_487,
                                &mut self.an_int_488,
                            );
                        }
                        self.tile_array[idx]
                            .as_mut()
                            .unwrap()
                            .wall
                            .as_mut()
                            .unwrap()
                            .primary = Some(primary);
                    }
                    if has_secondary {
                        let mut secondary = self.tile_array[idx]
                            .as_mut()
                            .unwrap()
                            .wall
                            .as_mut()
                            .unwrap()
                            .secondary
                            .take()
                            .unwrap();
                        {
                            let second_model = secondary.as_static_model_mut().unwrap();
                            model.merge_normals(
                                second_model,
                                pos_x,
                                i3,
                                pos_z,
                                flag,
                                &mut self.an_int_array_486,
                                &mut self.an_int_array_487,
                                &mut self.an_int_488,
                            );
                        }
                        self.tile_array[idx]
                            .as_mut()
                            .unwrap()
                            .wall
                            .as_mut()
                            .unwrap()
                            .secondary = Some(secondary);
                    }

                    let entity_count = self.tile_array[idx].as_ref().unwrap().entity_count;
                    for e in 0..entity_count as usize {
                        let entity_rc =
                            self.tile_array[idx].as_ref().unwrap().interactive_objects[e].clone();
                        let Some(entity_rc) = entity_rc else { continue };
                        let has_normals = entity_rc
                            .borrow()
                            .renderable
                            .as_ref()
                            .and_then(|r| r.as_static_model())
                            .map(|m| m.has_vertex_normals())
                            .unwrap_or(false);
                        if !has_normals {
                            continue;
                        }
                        let (tile_left, tile_right, tile_top, tile_bottom) = {
                            let b = entity_rc.borrow();
                            (b.tile_left, b.tile_right, b.tile_top, b.tile_bottom)
                        };
                        let k3 = (tile_right - tile_left) + 1;
                        let l3 = (tile_bottom - tile_top) + 1;
                        let entity_pos_x = (tile_left - x) * 128 + (k3 - j) * 64;
                        let entity_pos_z = (tile_top - y) * 128 + (l3 - k) * 64;
                        let mut b = entity_rc.borrow_mut();
                        let second_model = b
                            .renderable
                            .as_mut()
                            .unwrap()
                            .as_static_model_mut()
                            .unwrap();
                        model.merge_normals(
                            second_model,
                            entity_pos_x,
                            i3,
                            entity_pos_z,
                            flag,
                            &mut self.an_int_array_486,
                            &mut self.an_int_array_487,
                            &mut self.an_int_488,
                        );
                    }
                }
            }
            position_x -= 1;
            flag = false;
        }
    }

    // Parameter order matches Java's own (y, x, z).
    pub fn shade_models(&mut self, vertex_heights: &[Vec<Vec<i32>>], y: i32, x: i32, z: i32) {
        let lightness = 64;
        let magnitude_multiplier = 768;
        let distance_from_origin = ((x * x + y * y + z * z) as f64).sqrt() as i32;
        let magnitude = magnitude_multiplier * distance_from_origin >> 8;
        for zz in 0..self.map_size_z {
            for xx in 0..self.map_size_x {
                for yy in 0..self.map_size_y {
                    let idx = self.idx(zz, xx, yy);
                    if self.tile_array[idx].is_none() {
                        continue;
                    }

                    let has_primary = self.tile_array[idx]
                        .as_ref()
                        .unwrap()
                        .wall
                        .as_ref()
                        .and_then(|w| w.primary.as_ref())
                        .and_then(|a| a.as_static_model())
                        .map(|m| m.has_vertex_normals())
                        .unwrap_or(false);
                    if has_primary {
                        let mut primary = self.tile_array[idx]
                            .as_mut()
                            .unwrap()
                            .wall
                            .as_mut()
                            .unwrap()
                            .primary
                            .take()
                            .unwrap();
                        {
                            let primary_model = primary.as_static_model_mut().unwrap();
                            self.method307(vertex_heights, zz, 1, 1, xx, yy, primary_model);
                        }
                        let has_secondary = self.tile_array[idx]
                            .as_ref()
                            .unwrap()
                            .wall
                            .as_ref()
                            .and_then(|w| w.secondary.as_ref())
                            .and_then(|a| a.as_static_model())
                            .map(|m| m.has_vertex_normals())
                            .unwrap_or(false);
                        if has_secondary {
                            let mut secondary = self.tile_array[idx]
                                .as_mut()
                                .unwrap()
                                .wall
                                .as_mut()
                                .unwrap()
                                .secondary
                                .take()
                                .unwrap();
                            {
                                let secondary_model = secondary.as_static_model_mut().unwrap();
                                self.method307(vertex_heights, zz, 1, 1, xx, yy, secondary_model);
                            }
                            {
                                let primary_model = primary.as_static_model_mut().unwrap();
                                let secondary_model = secondary.as_static_model_mut().unwrap();
                                primary_model.merge_normals(
                                    secondary_model,
                                    0,
                                    0,
                                    0,
                                    false,
                                    &mut self.an_int_array_486,
                                    &mut self.an_int_array_487,
                                    &mut self.an_int_488,
                                );
                            }
                            secondary
                                .as_static_model_mut()
                                .unwrap()
                                .handle_shading(lightness, magnitude, x, y, z);
                            self.tile_array[idx]
                                .as_mut()
                                .unwrap()
                                .wall
                                .as_mut()
                                .unwrap()
                                .secondary = Some(secondary);
                        }
                        primary
                            .as_static_model_mut()
                            .unwrap()
                            .handle_shading(lightness, magnitude, x, y, z);
                        self.tile_array[idx]
                            .as_mut()
                            .unwrap()
                            .wall
                            .as_mut()
                            .unwrap()
                            .primary = Some(primary);
                    }

                    let entity_count = self.tile_array[idx].as_ref().unwrap().entity_count;
                    for e in 0..entity_count as usize {
                        let entity_rc =
                            self.tile_array[idx].as_ref().unwrap().interactive_objects[e].clone();
                        let Some(entity_rc) = entity_rc else { continue };
                        let has_normals = entity_rc
                            .borrow()
                            .renderable
                            .as_ref()
                            .and_then(|r| r.as_static_model())
                            .map(|m| m.has_vertex_normals())
                            .unwrap_or(false);
                        if !has_normals {
                            continue;
                        }
                        let (tile_left, tile_right, tile_top, tile_bottom) = {
                            let b = entity_rc.borrow();
                            (b.tile_left, b.tile_right, b.tile_top, b.tile_bottom)
                        };
                        let entity_j = (tile_right - tile_left) + 1;
                        let entity_k = (tile_bottom - tile_top) + 1;
                        let mut b = entity_rc.borrow_mut();
                        let entity_model = b
                            .renderable
                            .as_mut()
                            .unwrap()
                            .as_static_model_mut()
                            .unwrap();
                        self.method307(
                            vertex_heights,
                            zz,
                            entity_j,
                            entity_k,
                            xx,
                            yy,
                            entity_model,
                        );
                        entity_model.handle_shading(lightness, magnitude, x, y, z);
                    }

                    let has_ground_decoration = self.tile_array[idx]
                        .as_ref()
                        .unwrap()
                        .ground_decoration
                        .as_ref()
                        .and_then(|gd| gd.renderable.as_ref())
                        .and_then(|r| r.as_static_model())
                        .map(|m| m.has_vertex_normals())
                        .unwrap_or(false);
                    if has_ground_decoration {
                        let mut renderable = self.tile_array[idx]
                            .as_mut()
                            .unwrap()
                            .ground_decoration
                            .as_mut()
                            .unwrap()
                            .renderable
                            .take()
                            .unwrap();
                        {
                            let ground_model = renderable.as_static_model_mut().unwrap();
                            self.method306(ground_model, xx, yy, zz);
                            ground_model.handle_shading(lightness, magnitude, x, y, z);
                        }
                        self.tile_array[idx]
                            .as_mut()
                            .unwrap()
                            .ground_decoration
                            .as_mut()
                            .unwrap()
                            .renderable = Some(renderable);
                    }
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
        game_object_defs: &crate::definition::GameObjectDefinitionIndex,
        animations: &[crate::definition::AnimationSequence],
        current_tick: i32,
        var_bits: &[crate::definition::VarBit],
        interface_settings: &[i32],
    ) {
        self.pick_resource_ids.clear();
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
        self.tile_visibility_map_offset =
            ((curve_y - 128) / 32) as usize * 32 + (curve_x / 64) as usize;
        self.camera_pos_x = camera_pos_x;
        self.camera_pos_z = camera_pos_z;
        self.camera_pos_y = camera_pos_y;
        crate::gpu::set_camera_view(crate::gpu::CameraView {
            origin: [
                camera_pos_x as f32,
                camera_pos_z as f32,
                camera_pos_y as f32,
            ],
            yaw_sin: self.curve_sine_x as f32 / 65536.0,
            yaw_cos: self.curve_cosine_x as f32 / 65536.0,
            pitch_sin: self.curve_sine_y as f32 / 65536.0,
            pitch_cos: self.curve_cosine_y as f32 / 65536.0,
        });
        self.camera_position_tile_x = camera_pos_x / 128;
        self.camera_position_tile_y = camera_pos_y / 128;
        self.plane = plane;
        self.current_position_x = (self.camera_position_tile_x - self.draw_distance).max(0);
        self.current_position_y = (self.camera_position_tile_y - self.draw_distance).max(0);
        self.map_bounds_x =
            (self.camera_position_tile_x + self.draw_distance).min(self.map_size_x);
        self.map_bounds_y =
            (self.camera_position_tile_y + self.draw_distance).min(self.map_size_y);
        self.process_culling();
        self.an_int_446 = 0;
        let trust_visibility_map = self.zoom <= crate::config::VISIBILITY_MAP_ZOOM_LIMIT;

        for z in self.current_position_z..self.map_size_z {
            for x in self.current_position_x..self.map_bounds_x {
                for y in self.current_position_y..self.map_bounds_y {
                    let i = self.idx(z, x, y);
                    if self.tile_array[i].is_some() {
                        let logic_height = self.tile_array[i].as_ref().unwrap().logic_height;
                        let map_x =
                            (x - self.camera_position_tile_x) + crate::config::BASE_DRAW_DISTANCE;
                        let map_y =
                            (y - self.camera_position_tile_y) + crate::config::BASE_DRAW_DISTANCE;
                        let visible_from_map = if !trust_visibility_map {
                            true
                        } else if Self::in_visibility_map(map_x, map_y) {
                            self.tile_visible(
                                self.tile_visibility_map_offset / 32,
                                self.tile_visibility_map_offset % 32,
                                map_x,
                                map_y,
                            )
                        } else {
                            self.tile_in_frustum(rasterizer, drawing_area, vertex_heights, z, x, y)
                        };
                        if logic_height > plane
                            || (!visible_from_map
                                && vertex_heights[z as usize][x as usize][y as usize]
                                    - camera_pos_z
                                    < 2000)
                        {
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
                for offset_x in -self.draw_distance..=0 {
                    let x = self.camera_position_tile_x + offset_x;
                    let x2 = self.camera_position_tile_x - offset_x;
                    if x >= self.current_position_x || x2 < self.map_bounds_x {
                        for offset_y in -self.draw_distance..=0 {
                            let y = self.camera_position_tile_y + offset_y;
                            let y2 = self.camera_position_tile_y - offset_y;
                            if x >= self.current_position_x {
                                if y >= self.current_position_y
                                    && self
                                        .tile_at(z, x, y)
                                        .as_ref()
                                        .map(|t| t.draw)
                                        .unwrap_or(false)
                                {
                                    self.walk_tile(
                                        rasterizer,
                                        drawing_area,
                                        vertex_heights,
                                        game_object_defs,
                                        animations,
                                        current_tick,
                                        var_bits,
                                        interface_settings,
                                        z,
                                        x,
                                        y,
                                        pass == 0,
                                    );
                                }
                                if y2 < self.map_bounds_y
                                    && self
                                        .tile_at(z, x, y2)
                                        .as_ref()
                                        .map(|t| t.draw)
                                        .unwrap_or(false)
                                {
                                    self.walk_tile(
                                        rasterizer,
                                        drawing_area,
                                        vertex_heights,
                                        game_object_defs,
                                        animations,
                                        current_tick,
                                        var_bits,
                                        interface_settings,
                                        z,
                                        x,
                                        y2,
                                        pass == 0,
                                    );
                                }
                            }
                            if x2 < self.map_bounds_x {
                                if y >= self.current_position_y
                                    && self
                                        .tile_at(z, x2, y)
                                        .as_ref()
                                        .map(|t| t.draw)
                                        .unwrap_or(false)
                                {
                                    self.walk_tile(
                                        rasterizer,
                                        drawing_area,
                                        vertex_heights,
                                        game_object_defs,
                                        animations,
                                        current_tick,
                                        var_bits,
                                        interface_settings,
                                        z,
                                        x2,
                                        y,
                                        pass == 0,
                                    );
                                }
                                if y2 < self.map_bounds_y
                                    && self
                                        .tile_at(z, x2, y2)
                                        .as_ref()
                                        .map(|t| t.draw)
                                        .unwrap_or(false)
                                {
                                    self.walk_tile(
                                        rasterizer,
                                        drawing_area,
                                        vertex_heights,
                                        game_object_defs,
                                        animations,
                                        current_tick,
                                        var_bits,
                                        interface_settings,
                                        z,
                                        x2,
                                        y2,
                                        pass == 0,
                                    );
                                }
                            }
                            if self.an_int_446 == 0 {
                                self.clicked = false;
                                return;
                            }
                        }
                    }
                }
            }
        }
        self.clicked = false;
    }

    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    fn walk_tile(
        &mut self,
        rasterizer: &mut crate::rasterizer::Rasterizer,
        drawing_area: &mut crate::gfx::DrawingArea,
        vertex_heights: &[Vec<Vec<i32>>],
        game_object_defs: &crate::definition::GameObjectDefinitionIndex,
        animations: &[crate::definition::AnimationSequence],
        current_tick: i32,
        var_bits: &[crate::definition::VarBit],
        interface_settings: &[i32],
        z: i32,
        x: i32,
        y: i32,
        mut flag: bool,
    ) {
        // Computed once as a plain local to avoid borrow conflicts with the self.tile_array
        // borrows the render_at_point call sites below need.
        let pick = Some(PickRequest {
            cursor_x: self.cursor_x,
            cursor_y: self.cursor_y,
        });
        self.tile_list.push_back((z, x, y));
        loop {
            let Some((gz, gx, gy)) = (loop {
                let Some(coords) = self.tile_list.pop_front() else {
                    return;
                };
                if self
                    .tile_at(coords.0, coords.1, coords.2)
                    .as_ref()
                    .map(|t| t.visible)
                    .unwrap_or(false)
                {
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
                    if z > 0
                        && self
                            .tile_at(z - 1, x, y)
                            .as_ref()
                            .map(|t| t.visible)
                            .unwrap_or(false)
                    {
                        skip = true;
                    }
                    let size_or = self
                        .tile_at(gz, gx, gy)
                        .as_ref()
                        .unwrap()
                        .interactive_objects_size_or;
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

                    if self
                        .tile_at(gz, gx, gy)
                        .as_ref()
                        .unwrap()
                        .tile_below
                        .is_some()
                    {
                        let below_plain = self
                            .tile_at(gz, gx, gy)
                            .as_ref()
                            .unwrap()
                            .tile_below
                            .as_ref()
                            .unwrap()
                            .plain_tile
                            .clone();
                        let below_shaped = self
                            .tile_at(gz, gx, gy)
                            .as_ref()
                            .unwrap()
                            .tile_below
                            .as_ref()
                            .unwrap()
                            .shaped_tile
                            .clone();
                        if let Some(plain_tile) = &below_plain {
                            if !self.is_tile_occluded(vertex_heights, x, y, 0) {
                                self.render_plain_tile(
                                    rasterizer,
                                    drawing_area,
                                    vertex_heights,
                                    plain_tile,
                                    x,
                                    y,
                                    0,
                                    self.curve_sine_x,
                                    self.curve_cosine_x,
                                    self.curve_sine_y,
                                    self.curve_cosine_y,
                                );
                            }
                        } else if let Some(shaped_tile) = &below_shaped {
                            if !self.is_tile_occluded(vertex_heights, x, y, 0) {
                                self.render_shaped_tile(
                                    rasterizer,
                                    drawing_area,
                                    shaped_tile,
                                    x,
                                    y,
                                    self.curve_sine_x,
                                    self.curve_cosine_x,
                                    self.curve_sine_y,
                                    self.curve_cosine_y,
                                );
                            }
                        }
                        let idx = self.idx(gz, gx, gy);
                        if let Some(wall) = self.tile_array[idx]
                            .as_mut()
                            .and_then(|t| t.tile_below.as_mut())
                            .and_then(|b| b.wall.as_mut())
                        {
                            let (wx, wz, wy, uid) = (wall.x, wall.z, wall.y, wall.uid);
                            if let Some(primary) = wall.primary.as_mut() {
                                let hit = primary.render_at_point(
                                    game_object_defs,
                                    animations,
                                    current_tick,
                                    var_bits,
                                    interface_settings,
                                    rasterizer,
                                    drawing_area,
                                    0,
                                    self.curve_sine_y,
                                    self.curve_cosine_y,
                                    self.curve_sine_x,
                                    self.curve_cosine_x,
                                    wx - self.camera_pos_x,
                                    wz - self.camera_pos_z,
                                    wy - self.camera_pos_y,
                                    uid,
                                    pick,
                                );
                                self.collect_pick(hit);
                            }
                        }
                        let below_entity_count = self.tile_array[idx]
                            .as_ref()
                            .and_then(|t| t.tile_below.as_ref())
                            .map(|b| b.entity_count)
                            .unwrap_or(0);
                        for e in 0..below_entity_count as usize {
                            let entity_rc = self.tile_array[idx]
                                .as_ref()
                                .and_then(|t| t.tile_below.as_ref())
                                .and_then(|b| b.interactive_objects[e].clone());
                            if let Some(entity_rc) = entity_rc {
                                let mut entity = entity_rc.borrow_mut();
                                let (rotation, wx, wz, wy, uid) = (
                                    entity.rotation,
                                    entity.world_x,
                                    entity.world_z,
                                    entity.world_y,
                                    entity.uid,
                                );
                                if let Some(renderable) = entity.renderable.as_mut() {
                                    let hit = renderable.render_at_point(
                                        game_object_defs,
                                        animations,
                                        current_tick,
                                        var_bits,
                                        interface_settings,
                                        rasterizer,
                                        drawing_area,
                                        rotation,
                                        self.curve_sine_y,
                                        self.curve_cosine_y,
                                        self.curve_sine_x,
                                        self.curve_cosine_x,
                                        wx - self.camera_pos_x,
                                        wz - self.camera_pos_z,
                                        wy - self.camera_pos_y,
                                        uid,
                                        pick,
                                    );
                                    self.collect_pick(hit);
                                }
                            }
                        }
                    }

                    let plain = self
                        .tile_at(gz, gx, gy)
                        .as_ref()
                        .unwrap()
                        .plain_tile
                        .clone();
                    let shaped = self
                        .tile_at(gz, gx, gy)
                        .as_ref()
                        .unwrap()
                        .shaped_tile
                        .clone();
                    let mut flag1 = false;
                    if let Some(plain_tile) = &plain {
                        if !self.is_tile_occluded(vertex_heights, x, y, l) {
                            flag1 = true;
                            self.render_plain_tile(
                                rasterizer,
                                drawing_area,
                                vertex_heights,
                                plain_tile,
                                x,
                                y,
                                l,
                                self.curve_sine_x,
                                self.curve_cosine_x,
                                self.curve_sine_y,
                                self.curve_cosine_y,
                            );
                        }
                    } else if let Some(shaped_tile) = &shaped {
                        if !self.is_tile_occluded(vertex_heights, x, y, l) {
                            flag1 = true;
                            self.render_shaped_tile(
                                rasterizer,
                                drawing_area,
                                shaped_tile,
                                x,
                                y,
                                self.curve_sine_x,
                                self.curve_cosine_x,
                                self.curve_sine_y,
                                self.curve_cosine_y,
                            );
                        }
                    }

                    let idx = self.idx(gz, gx, gy);
                    let has_wall = self.tile_array[idx].as_ref().unwrap().wall.is_some();
                    let has_wall_decoration = self.tile_array[idx]
                        .as_ref()
                        .unwrap()
                        .wall_decoration
                        .is_some();
                    let mut j1 = 0i32;
                    let mut j2 = 0i32;
                    if has_wall || has_wall_decoration {
                        if self.camera_position_tile_x == x {
                            j1 += 1;
                        } else if self.camera_position_tile_x < x {
                            j1 += 2;
                        }
                        if self.camera_position_tile_y == y {
                            j1 += 3;
                        } else if self.camera_position_tile_y > y {
                            j1 += 6;
                        }
                        j2 = AN_INT_ARRAY_478[j1 as usize];
                        self.tile_array[idx].as_mut().unwrap().an_int_1328 =
                            AN_INT_ARRAY_480[j1 as usize];
                    }
                    if has_wall {
                        let (worientation, worientation2, wx, wz, wy, wuid) = {
                            let wall = self.tile_array[idx]
                                .as_ref()
                                .unwrap()
                                .wall
                                .as_ref()
                                .unwrap();
                            (
                                wall.orientation,
                                wall.orientation2,
                                wall.x,
                                wall.z,
                                wall.y,
                                wall.uid,
                            )
                        };
                        if worientation & AN_INT_ARRAY_479[j1 as usize] != 0 {
                            let (wall_cull_direction, an_int_1326) = match worientation {
                                16 => (3, AN_INT_ARRAY_481[j1 as usize]),
                                32 => (6, AN_INT_ARRAY_482[j1 as usize]),
                                64 => (12, AN_INT_ARRAY_483[j1 as usize]),
                                _ => (9, AN_INT_ARRAY_484[j1 as usize]),
                            };
                            let tile = self.tile_array[idx].as_mut().unwrap();
                            tile.wall_cull_direction = wall_cull_direction;
                            tile.an_int_1326 = an_int_1326;
                            tile.an_int_1327 = wall_cull_direction - an_int_1326;
                        } else {
                            self.tile_array[idx].as_mut().unwrap().wall_cull_direction = 0;
                        }

                        if worientation & j2 != 0
                            && !self.is_wall_occluded(vertex_heights, x, y, l, worientation)
                        {
                            if let Some(primary) = self.tile_array[idx]
                                .as_mut()
                                .unwrap()
                                .wall
                                .as_mut()
                                .unwrap()
                                .primary
                                .as_mut()
                            {
                                let hit = primary.render_at_point(
                                    game_object_defs,
                                    animations,
                                    current_tick,
                                    var_bits,
                                    interface_settings,
                                    rasterizer,
                                    drawing_area,
                                    0,
                                    self.curve_sine_y,
                                    self.curve_cosine_y,
                                    self.curve_sine_x,
                                    self.curve_cosine_x,
                                    wx - self.camera_pos_x,
                                    wz - self.camera_pos_z,
                                    wy - self.camera_pos_y,
                                    wuid,
                                    pick,
                                );
                                self.collect_pick(hit);
                            }
                        }
                        if worientation2 & j2 != 0
                            && !self.is_wall_occluded(vertex_heights, x, y, l, worientation2)
                        {
                            if let Some(secondary) = self.tile_array[idx]
                                .as_mut()
                                .unwrap()
                                .wall
                                .as_mut()
                                .unwrap()
                                .secondary
                                .as_mut()
                            {
                                let hit = secondary.render_at_point(
                                    game_object_defs,
                                    animations,
                                    current_tick,
                                    var_bits,
                                    interface_settings,
                                    rasterizer,
                                    drawing_area,
                                    0,
                                    self.curve_sine_y,
                                    self.curve_cosine_y,
                                    self.curve_sine_x,
                                    self.curve_cosine_x,
                                    wx - self.camera_pos_x,
                                    wz - self.camera_pos_z,
                                    wy - self.camera_pos_y,
                                    wuid,
                                    pick,
                                );
                                self.collect_pick(hit);
                            }
                        }
                    }
                    if has_wall_decoration {
                        let model_height = self.tile_array[idx]
                            .as_ref()
                            .unwrap()
                            .wall_decoration
                            .as_ref()
                            .unwrap()
                            .renderable
                            .as_ref()
                            .map(|r| r.model_height)
                            .unwrap_or(1000);
                        if !self.is_wall_decoration_occluded(vertex_heights, l, x, y, model_height)
                        {
                            let (face, config_bits, wx, wz, wy, wuid) = {
                                let wd = self.tile_array[idx]
                                    .as_ref()
                                    .unwrap()
                                    .wall_decoration
                                    .as_ref()
                                    .unwrap();
                                (wd.face, wd.config_bits, wd.x, wd.z, wd.y, wd.uid)
                            };
                            if config_bits & j2 != 0 {
                                if let Some(renderable) = self.tile_array[idx]
                                    .as_mut()
                                    .unwrap()
                                    .wall_decoration
                                    .as_mut()
                                    .unwrap()
                                    .renderable
                                    .as_mut()
                                {
                                    let hit = renderable.render_at_point(
                                        game_object_defs,
                                        animations,
                                        current_tick,
                                        var_bits,
                                        interface_settings,
                                        rasterizer,
                                        drawing_area,
                                        face,
                                        self.curve_sine_y,
                                        self.curve_cosine_y,
                                        self.curve_sine_x,
                                        self.curve_cosine_x,
                                        wx - self.camera_pos_x,
                                        wz - self.camera_pos_z,
                                        wy - self.camera_pos_y,
                                        wuid,
                                        pick,
                                    );
                                    self.collect_pick(hit);
                                }
                            } else if config_bits & 0x300 != 0 {
                                let j4 = wx - self.camera_pos_x;
                                let l5 = wz - self.camera_pos_z;
                                let k6 = wy - self.camera_pos_y;
                                let i8 = face;
                                let k9 = if i8 == 1 || i8 == 2 { -j4 } else { j4 };
                                let k10 = if i8 == 2 || i8 == 3 { -k6 } else { k6 };
                                if config_bits & 0x100 != 0 && k10 < k9 {
                                    let i11 = j4 + FACE_OFFSET_X2[i8 as usize];
                                    let k11 = k6 + FACE_OFFSET_Y2[i8 as usize];
                                    if let Some(renderable) = self.tile_array[idx]
                                        .as_mut()
                                        .unwrap()
                                        .wall_decoration
                                        .as_mut()
                                        .unwrap()
                                        .renderable
                                        .as_mut()
                                    {
                                        let hit = renderable.render_at_point(
                                            game_object_defs,
                                            animations,
                                            current_tick,
                                            var_bits,
                                            interface_settings,
                                            rasterizer,
                                            drawing_area,
                                            i8 * 512 + 256,
                                            self.curve_sine_y,
                                            self.curve_cosine_y,
                                            self.curve_sine_x,
                                            self.curve_cosine_x,
                                            i11,
                                            l5,
                                            k11,
                                            wuid,
                                            pick,
                                        );
                                        self.collect_pick(hit);
                                    }
                                }
                                if config_bits & 0x200 != 0 && k10 > k9 {
                                    let j11 = j4 + FACE_OFFSET_X3[i8 as usize];
                                    let l11 = k6 + FACE_OFFSET_Y3[i8 as usize];
                                    if let Some(renderable) = self.tile_array[idx]
                                        .as_mut()
                                        .unwrap()
                                        .wall_decoration
                                        .as_mut()
                                        .unwrap()
                                        .renderable
                                        .as_mut()
                                    {
                                        let hit = renderable.render_at_point(
                                            game_object_defs,
                                            animations,
                                            current_tick,
                                            var_bits,
                                            interface_settings,
                                            rasterizer,
                                            drawing_area,
                                            (i8 * 512 + 1280) & 0x7ff,
                                            self.curve_sine_y,
                                            self.curve_cosine_y,
                                            self.curve_sine_x,
                                            self.curve_cosine_x,
                                            j11,
                                            l5,
                                            l11,
                                            wuid,
                                            pick,
                                        );
                                        self.collect_pick(hit);
                                    }
                                }
                            }
                        }
                    }

                    if flag1 {
                        if let Some(ground_decoration) = self.tile_array[idx]
                            .as_mut()
                            .unwrap()
                            .ground_decoration
                            .as_mut()
                        {
                            let (gx2, gz2, gy2, guid) = (
                                ground_decoration.x,
                                ground_decoration.z,
                                ground_decoration.y,
                                ground_decoration.uid,
                            );
                            if let Some(renderable) = ground_decoration.renderable.as_mut() {
                                let hit = renderable.render_at_point(
                                    game_object_defs,
                                    animations,
                                    current_tick,
                                    var_bits,
                                    interface_settings,
                                    rasterizer,
                                    drawing_area,
                                    0,
                                    self.curve_sine_y,
                                    self.curve_cosine_y,
                                    self.curve_sine_x,
                                    self.curve_cosine_x,
                                    gx2 - self.camera_pos_x,
                                    gz2 - self.camera_pos_z,
                                    gy2 - self.camera_pos_y,
                                    guid,
                                    pick,
                                );
                                self.collect_pick(hit);
                            }
                        }
                        if let Some(ground_item_tile) = self.tile_array[idx]
                            .as_mut()
                            .unwrap()
                            .ground_item_tile
                            .as_mut()
                        {
                            if ground_item_tile.an_int_52 == 0 {
                                let (gx2, gz2, gy2, guid) = (
                                    ground_item_tile.x,
                                    ground_item_tile.z,
                                    ground_item_tile.y,
                                    ground_item_tile.uid,
                                );
                                // Collected into a local first to avoid a borrow conflict with
                                // self.tile_array.
                                let mut hits = Vec::new();
                                for renderable in [
                                    ground_item_tile.second_ground_item.as_mut(),
                                    ground_item_tile.third_ground_item.as_mut(),
                                    ground_item_tile.first_ground_item.as_mut(),
                                ] {
                                    if let Some(renderable) = renderable {
                                        let hit = renderable.render_at_point(
                                            game_object_defs,
                                            animations,
                                            current_tick,
                                            var_bits,
                                            interface_settings,
                                            rasterizer,
                                            drawing_area,
                                            0,
                                            self.curve_sine_y,
                                            self.curve_cosine_y,
                                            self.curve_sine_x,
                                            self.curve_cosine_x,
                                            gx2 - self.camera_pos_x,
                                            gz2 - self.camera_pos_z,
                                            gy2 - self.camera_pos_y,
                                            guid,
                                            pick,
                                        );
                                        hits.push(hit);
                                    }
                                }
                                for hit in hits {
                                    self.collect_pick(hit);
                                }
                            }
                        }
                    }

                    let size_or = self
                        .tile_at(gz, gx, gy)
                        .as_ref()
                        .unwrap()
                        .interactive_objects_size_or;
                    if size_or != 0 {
                        if x < self.camera_position_tile_x
                            && (size_or & 4) != 0
                            && self
                                .tile_at(z, x + 1, y)
                                .as_ref()
                                .map(|t| t.visible)
                                .unwrap_or(false)
                        {
                            self.tile_list.push_back((z, x + 1, y));
                        }
                        if y < self.camera_position_tile_y
                            && (size_or & 2) != 0
                            && self
                                .tile_at(z, x, y + 1)
                                .as_ref()
                                .map(|t| t.visible)
                                .unwrap_or(false)
                        {
                            self.tile_list.push_back((z, x, y + 1));
                        }
                        if x > self.camera_position_tile_x
                            && (size_or & 1) != 0
                            && self
                                .tile_at(z, x - 1, y)
                                .as_ref()
                                .map(|t| t.visible)
                                .unwrap_or(false)
                        {
                            self.tile_list.push_back((z, x - 1, y));
                        }
                        if y > self.camera_position_tile_y
                            && (size_or & 8) != 0
                            && self
                                .tile_at(z, x, y - 1)
                                .as_ref()
                                .map(|t| t.visible)
                                .unwrap_or(false)
                        {
                            self.tile_list.push_back((z, x, y - 1));
                        }
                    }
                }
            }

            let idx = self.idx(gz, gx, gy);
            let (tile_wall_cull_direction, tile_an_int_1326) = {
                let t = self.tile_array[idx].as_ref().unwrap();
                (t.wall_cull_direction, t.an_int_1326)
            };
            if tile_wall_cull_direction != 0 {
                let entity_count = self.tile_array[idx].as_ref().unwrap().entity_count;
                let mut redraw = true;
                for e in 0..entity_count as usize {
                    let (an_528, size) = {
                        let t = self.tile_array[idx].as_ref().unwrap();
                        (
                            t.interactive_objects[e]
                                .as_ref()
                                .unwrap()
                                .borrow()
                                .an_int_528,
                            t.interactive_objects_size[e],
                        )
                    };
                    if an_528 == self.an_int_448
                        || (size & tile_wall_cull_direction) != tile_an_int_1326
                    {
                        continue;
                    }
                    redraw = false;
                    break;
                }
                if redraw {
                    let (worientation, wx, wz, wy, wuid) = {
                        let wall = self.tile_array[idx]
                            .as_ref()
                            .unwrap()
                            .wall
                            .as_ref()
                            .unwrap();
                        (wall.orientation, wall.x, wall.z, wall.y, wall.uid)
                    };
                    if !self.is_wall_occluded(vertex_heights, x, y, l, worientation) {
                        if let Some(primary) = self.tile_array[idx]
                            .as_mut()
                            .unwrap()
                            .wall
                            .as_mut()
                            .unwrap()
                            .primary
                            .as_mut()
                        {
                            let hit = primary.render_at_point(
                                game_object_defs,
                                animations,
                                current_tick,
                                var_bits,
                                interface_settings,
                                rasterizer,
                                drawing_area,
                                0,
                                self.curve_sine_y,
                                self.curve_cosine_y,
                                self.curve_sine_x,
                                self.curve_cosine_x,
                                wx - self.camera_pos_x,
                                wz - self.camera_pos_z,
                                wy - self.camera_pos_y,
                                wuid,
                                pick,
                            );
                            self.collect_pick(hit);
                        }
                    }
                    self.tile_array[idx].as_mut().unwrap().wall_cull_direction = 0;
                }
            }

            if self.tile_array[idx].as_ref().unwrap().draw_entities {
                let entity_count = self.tile_array[idx].as_ref().unwrap().entity_count;
                self.tile_array[idx].as_mut().unwrap().draw_entities = false;
                // Local Vec instead of Java's reused static `interactiveObjects` scratch array.
                let mut sort_list: Vec<SharedEntity> = Vec::new();
                'skip_entity: for e in 0..entity_count as usize {
                    let entity_rc = std::rc::Rc::clone(
                        self.tile_array[idx].as_ref().unwrap().interactive_objects[e]
                            .as_ref()
                            .unwrap(),
                    );
                    let an_528 = entity_rc.borrow().an_int_528;
                    if an_528 == self.an_int_448 {
                        continue;
                    }
                    let (tile_left, tile_right, tile_top, tile_bottom) = {
                        let e = entity_rc.borrow();
                        (e.tile_left, e.tile_right, e.tile_top, e.tile_bottom)
                    };
                    for ex in tile_left..=tile_right {
                        for ey in tile_top..=tile_bottom {
                            let (t_draw, t_wall_cull_direction) = self
                                .tile_at(z, ex, ey)
                                .as_ref()
                                .map(|t| (t.draw, t.wall_cull_direction))
                                .unwrap_or((false, 0));
                            if t_draw {
                                self.tile_array[idx].as_mut().unwrap().draw_entities = true;
                            } else {
                                if t_wall_cull_direction == 0 {
                                    continue;
                                }
                                let mut l6 = 0;
                                if ex > tile_left {
                                    l6 += 1;
                                }
                                if ex < tile_right {
                                    l6 += 4;
                                }
                                if ey > tile_top {
                                    l6 += 8;
                                }
                                if ey < tile_bottom {
                                    l6 += 2;
                                }
                                let tile_an_int_1327 =
                                    self.tile_array[idx].as_ref().unwrap().an_int_1327;
                                if (l6 & t_wall_cull_direction) != tile_an_int_1327 {
                                    continue;
                                }
                                self.tile_array[idx].as_mut().unwrap().draw_entities = true;
                            }
                            continue 'skip_entity;
                        }
                    }

                    sort_list.push(std::rc::Rc::clone(&entity_rc));
                    let mut i5 = self.camera_position_tile_x - tile_left;
                    let i6 = tile_right - self.camera_position_tile_x;
                    if i6 > i5 {
                        i5 = i6;
                    }
                    let i7 = self.camera_position_tile_y - tile_top;
                    let j8 = tile_bottom - self.camera_position_tile_y;
                    let an_527 = if j8 > i7 { i5 + j8 } else { i5 + i7 };
                    entity_rc.borrow_mut().an_int_527 = an_527;
                }

                while !sort_list.is_empty() {
                    let mut best_value = -50;
                    let mut best_index: Option<usize> = None;
                    for (j5, entity) in sort_list.iter().enumerate() {
                        let entity_ref = entity.borrow();
                        if entity_ref.an_int_528 == self.an_int_448 {
                            continue;
                        }
                        if entity_ref.an_int_527 > best_value {
                            best_value = entity_ref.an_int_527;
                            best_index = Some(j5);
                        } else if entity_ref.an_int_527 == best_value {
                            let j7 = entity_ref.world_x - self.camera_pos_x;
                            let k8 = entity_ref.world_y - self.camera_pos_y;
                            let best = sort_list[best_index.unwrap()].borrow();
                            let l9 = best.world_x - self.camera_pos_x;
                            let l10 = best.world_y - self.camera_pos_y;
                            if j7 * j7 + k8 * k8 > l9 * l9 + l10 * l10 {
                                best_index = Some(j5);
                            }
                        }
                    }
                    let Some(best_index) = best_index else { break };
                    let entity_rc = std::rc::Rc::clone(&sort_list[best_index]);
                    entity_rc.borrow_mut().an_int_528 = self.an_int_448;

                    let (
                        rotation,
                        model_height,
                        tile_left,
                        tile_right,
                        tile_top,
                        tile_bottom,
                        wx,
                        wz,
                        wy,
                        uid,
                    ) = {
                        let e = entity_rc.borrow();
                        let model_height = e
                            .renderable
                            .as_ref()
                            .map(|r| r.model_height)
                            .unwrap_or(1000);
                        (
                            e.rotation,
                            model_height,
                            e.tile_left,
                            e.tile_right,
                            e.tile_top,
                            e.tile_bottom,
                            e.world_x,
                            e.world_z,
                            e.world_y,
                            e.uid,
                        )
                    };
                    if !self.is_region_occluded(
                        vertex_heights,
                        tile_left,
                        tile_right,
                        tile_top,
                        tile_bottom,
                        l,
                        model_height,
                    ) {
                        if let Some(renderable) = entity_rc.borrow_mut().renderable.as_mut() {
                            let hit = renderable.render_at_point(
                                game_object_defs,
                                animations,
                                current_tick,
                                var_bits,
                                interface_settings,
                                rasterizer,
                                drawing_area,
                                rotation,
                                self.curve_sine_y,
                                self.curve_cosine_y,
                                self.curve_sine_x,
                                self.curve_cosine_x,
                                wx - self.camera_pos_x,
                                wz - self.camera_pos_z,
                                wy - self.camera_pos_y,
                                uid,
                                pick,
                            );
                            self.collect_pick(hit);
                        }
                    }

                    for ex in tile_left..=tile_right {
                        for ey in tile_top..=tile_bottom {
                            let (t_wall_cull_direction, t_visible) = self
                                .tile_at(z, ex, ey)
                                .as_ref()
                                .map(|t| (t.wall_cull_direction, t.visible))
                                .unwrap_or((0, false));
                            if t_wall_cull_direction != 0 {
                                self.tile_list.push_back((z, ex, ey));
                            } else if (ex != x || ey != y) && t_visible {
                                self.tile_list.push_back((z, ex, ey));
                            }
                        }
                    }
                }
                if self.tile_array[idx].as_ref().unwrap().draw_entities {
                    continue;
                }
            }

            let (visible, wall_cull_direction) = {
                let t = self.tile_at(gz, gx, gy).as_ref().unwrap();
                (t.visible, t.wall_cull_direction)
            };
            if !visible || wall_cull_direction != 0 {
                continue;
            }
            if x <= self.camera_position_tile_x
                && x > self.current_position_x
                && self
                    .tile_at(z, x - 1, y)
                    .as_ref()
                    .map(|t| t.visible)
                    .unwrap_or(false)
            {
                continue;
            }
            if x >= self.camera_position_tile_x
                && x < self.map_bounds_x - 1
                && self
                    .tile_at(z, x + 1, y)
                    .as_ref()
                    .map(|t| t.visible)
                    .unwrap_or(false)
            {
                continue;
            }
            if y <= self.camera_position_tile_y
                && y > self.current_position_y
                && self
                    .tile_at(z, x, y - 1)
                    .as_ref()
                    .map(|t| t.visible)
                    .unwrap_or(false)
            {
                continue;
            }
            if y >= self.camera_position_tile_y
                && y < self.map_bounds_y - 1
                && self
                    .tile_at(z, x, y + 1)
                    .as_ref()
                    .map(|t| t.visible)
                    .unwrap_or(false)
            {
                continue;
            }
            self.tile_at_mut(gz, gx, gy).visible = false;
            self.an_int_446 -= 1;

            let idx = self.idx(gz, gx, gy);
            let ground_item_an_int_52 = self.tile_array[idx]
                .as_ref()
                .unwrap()
                .ground_item_tile
                .as_ref()
                .map(|g| g.an_int_52)
                .unwrap_or(0);
            if ground_item_an_int_52 != 0 {
                let (gi_x, gi_y, gi_z, gi_uid) = {
                    let g = self.tile_array[idx]
                        .as_ref()
                        .unwrap()
                        .ground_item_tile
                        .as_ref()
                        .unwrap();
                    (g.x, g.y, g.z, g.uid)
                };
                for slot in [2usize, 3, 1] {
                    let Some(item) = self.tile_array[idx]
                        .as_mut()
                        .unwrap()
                        .ground_item_tile
                        .as_mut()
                        .and_then(|g| match slot {
                            2 => g.second_ground_item.as_mut(),
                            3 => g.third_ground_item.as_mut(),
                            _ => g.first_ground_item.as_mut(),
                        })
                    else {
                        continue;
                    };
                    let hit = item.render_at_point(
                        game_object_defs,
                        animations,
                        current_tick,
                        var_bits,
                        interface_settings,
                        rasterizer,
                        drawing_area,
                        0,
                        self.curve_sine_y,
                        self.curve_cosine_y,
                        self.curve_sine_x,
                        self.curve_cosine_x,
                        gi_x - self.camera_pos_x,
                        gi_z - self.camera_pos_z - ground_item_an_int_52,
                        gi_y - self.camera_pos_y,
                        gi_uid,
                        pick,
                    );
                    self.collect_pick(hit);
                }
            }
            let tile_an_int_1328 = self.tile_array[idx].as_ref().unwrap().an_int_1328;
            if tile_an_int_1328 != 0 {
                let has_wall_decoration = self.tile_array[idx]
                    .as_ref()
                    .unwrap()
                    .wall_decoration
                    .is_some();
                if has_wall_decoration {
                    let model_height = self.tile_array[idx]
                        .as_ref()
                        .unwrap()
                        .wall_decoration
                        .as_ref()
                        .unwrap()
                        .renderable
                        .as_ref()
                        .map(|r| r.model_height)
                        .unwrap_or(1000);
                    if !self.is_wall_decoration_occluded(vertex_heights, l, x, y, model_height) {
                        let (face, config_bits, wx, wz, wy, wuid) = {
                            let wd = self.tile_array[idx]
                                .as_ref()
                                .unwrap()
                                .wall_decoration
                                .as_ref()
                                .unwrap();
                            (wd.face, wd.config_bits, wd.x, wd.z, wd.y, wd.uid)
                        };
                        if config_bits & tile_an_int_1328 != 0 {
                            if let Some(renderable) = self.tile_array[idx]
                                .as_mut()
                                .unwrap()
                                .wall_decoration
                                .as_mut()
                                .unwrap()
                                .renderable
                                .as_mut()
                            {
                                let hit = renderable.render_at_point(
                                    game_object_defs,
                                    animations,
                                    current_tick,
                                    var_bits,
                                    interface_settings,
                                    rasterizer,
                                    drawing_area,
                                    face,
                                    self.curve_sine_y,
                                    self.curve_cosine_y,
                                    self.curve_sine_x,
                                    self.curve_cosine_x,
                                    wx - self.camera_pos_x,
                                    wz - self.camera_pos_z,
                                    wy - self.camera_pos_y,
                                    wuid,
                                    pick,
                                );
                                self.collect_pick(hit);
                            }
                        } else if config_bits & 0x300 != 0 {
                            let l2 = wx - self.camera_pos_x;
                            let j3 = wz - self.camera_pos_z;
                            let i4 = wy - self.camera_pos_y;
                            let j6 = if face == 1 || face == 2 { -l2 } else { l2 };
                            let l7 = if face == 2 || face == 3 { -i4 } else { i4 };
                            if config_bits & 0x100 != 0 && l7 >= j6 {
                                let i9 = l2 + FACE_OFFSET_X2[face as usize];
                                let i10 = i4 + FACE_OFFSET_Y2[face as usize];
                                if let Some(renderable) = self.tile_array[idx]
                                    .as_mut()
                                    .unwrap()
                                    .wall_decoration
                                    .as_mut()
                                    .unwrap()
                                    .renderable
                                    .as_mut()
                                {
                                    let hit = renderable.render_at_point(
                                        game_object_defs,
                                        animations,
                                        current_tick,
                                        var_bits,
                                        interface_settings,
                                        rasterizer,
                                        drawing_area,
                                        face * 512 + 256,
                                        self.curve_sine_y,
                                        self.curve_cosine_y,
                                        self.curve_sine_x,
                                        self.curve_cosine_x,
                                        i9,
                                        j3,
                                        i10,
                                        wuid,
                                        pick,
                                    );
                                    self.collect_pick(hit);
                                }
                            }
                            if config_bits & 0x200 != 0 && l7 <= j6 {
                                let j9 = l2 + FACE_OFFSET_X3[face as usize];
                                let j10 = i4 + FACE_OFFSET_Y3[face as usize];
                                if let Some(renderable) = self.tile_array[idx]
                                    .as_mut()
                                    .unwrap()
                                    .wall_decoration
                                    .as_mut()
                                    .unwrap()
                                    .renderable
                                    .as_mut()
                                {
                                    let hit = renderable.render_at_point(
                                        game_object_defs,
                                        animations,
                                        current_tick,
                                        var_bits,
                                        interface_settings,
                                        rasterizer,
                                        drawing_area,
                                        (face * 512 + 1280) & 0x7ff,
                                        self.curve_sine_y,
                                        self.curve_cosine_y,
                                        self.curve_sine_x,
                                        self.curve_cosine_x,
                                        j9,
                                        j3,
                                        j10,
                                        wuid,
                                        pick,
                                    );
                                    self.collect_pick(hit);
                                }
                            }
                        }
                    }
                }
                let has_wall = self.tile_array[idx].as_ref().unwrap().wall.is_some();
                if has_wall {
                    let (worientation, worientation2, wx, wz, wy, wuid) = {
                        let wall = self.tile_array[idx]
                            .as_ref()
                            .unwrap()
                            .wall
                            .as_ref()
                            .unwrap();
                        (
                            wall.orientation,
                            wall.orientation2,
                            wall.x,
                            wall.z,
                            wall.y,
                            wall.uid,
                        )
                    };
                    if worientation2 & tile_an_int_1328 != 0
                        && !self.is_wall_occluded(vertex_heights, x, y, l, worientation2)
                    {
                        if let Some(secondary) = self.tile_array[idx]
                            .as_mut()
                            .unwrap()
                            .wall
                            .as_mut()
                            .unwrap()
                            .secondary
                            .as_mut()
                        {
                            let hit = secondary.render_at_point(
                                game_object_defs,
                                animations,
                                current_tick,
                                var_bits,
                                interface_settings,
                                rasterizer,
                                drawing_area,
                                0,
                                self.curve_sine_y,
                                self.curve_cosine_y,
                                self.curve_sine_x,
                                self.curve_cosine_x,
                                wx - self.camera_pos_x,
                                wz - self.camera_pos_z,
                                wy - self.camera_pos_y,
                                wuid,
                                pick,
                            );
                            self.collect_pick(hit);
                        }
                    }
                    if worientation & tile_an_int_1328 != 0
                        && !self.is_wall_occluded(vertex_heights, x, y, l, worientation)
                    {
                        if let Some(primary) = self.tile_array[idx]
                            .as_mut()
                            .unwrap()
                            .wall
                            .as_mut()
                            .unwrap()
                            .primary
                            .as_mut()
                        {
                            let hit = primary.render_at_point(
                                game_object_defs,
                                animations,
                                current_tick,
                                var_bits,
                                interface_settings,
                                rasterizer,
                                drawing_area,
                                0,
                                self.curve_sine_y,
                                self.curve_cosine_y,
                                self.curve_sine_x,
                                self.curve_cosine_x,
                                wx - self.camera_pos_x,
                                wz - self.camera_pos_z,
                                wy - self.camera_pos_y,
                                wuid,
                                pick,
                            );
                            self.collect_pick(hit);
                        }
                    }
                }
            }

            if z < self.map_size_z - 1
                && self
                    .tile_at(z + 1, x, y)
                    .as_ref()
                    .map(|t| t.visible)
                    .unwrap_or(false)
            {
                self.tile_list.push_back((z + 1, x, y));
            }
            if x < self.camera_position_tile_x
                && self
                    .tile_at(z, x + 1, y)
                    .as_ref()
                    .map(|t| t.visible)
                    .unwrap_or(false)
            {
                self.tile_list.push_back((z, x + 1, y));
            }
            if y < self.camera_position_tile_y
                && self
                    .tile_at(z, x, y + 1)
                    .as_ref()
                    .map(|t| t.visible)
                    .unwrap_or(false)
            {
                self.tile_list.push_back((z, x, y + 1));
            }
            if x > self.camera_position_tile_x
                && self
                    .tile_at(z, x - 1, y)
                    .as_ref()
                    .map(|t| t.visible)
                    .unwrap_or(false)
            {
                self.tile_list.push_back((z, x - 1, y));
            }
            if y > self.camera_position_tile_y
                && self
                    .tile_at(z, x, y - 1)
                    .as_ref()
                    .map(|t| t.visible)
                    .unwrap_or(false)
            {
                self.tile_list.push_back((z, x, y - 1));
            }
        }
    }

    fn tile_at_mut(&mut self, z: i32, x: i32, y: i32) -> &mut Tile {
        let i = self.idx(z, x, y);
        self.tile_array[i].as_mut().unwrap()
    }

    // Rust-only test helper - counts placed objects that actually got a real Animable.
    #[cfg(test)]
    pub fn count_placed_renderables(&self) -> usize {
        let mut count = 0;
        for tile in self.tile_array.iter().flatten() {
            if tile
                .wall
                .as_ref()
                .is_some_and(|w| w.primary.is_some() || w.secondary.is_some())
            {
                count += 1;
            }
            if tile
                .wall_decoration
                .as_ref()
                .is_some_and(|w| w.renderable.is_some())
            {
                count += 1;
            }
            if tile
                .ground_decoration
                .as_ref()
                .is_some_and(|g| g.renderable.is_some())
            {
                count += 1;
            }
            for e in 0..tile.entity_count as usize {
                if tile.interactive_objects[e]
                    .as_ref()
                    .is_some_and(|e| e.borrow().renderable.is_some())
                {
                    count += 1;
                }
            }
        }
        count
    }
}
