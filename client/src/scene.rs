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

pub struct WorldController {
    interactive_object_cache: Vec<Option<()>>,
    an_int_array_486: Vec<i32>,
    an_int_array_487: Vec<i32>,
    tile_array: Vec<Option<()>>,
    an_int_array_array_array_445: Vec<i32>,
}

impl WorldController {
    pub fn new() -> Self {
        let map_size_z = 4;
        let map_size_x = 104;
        let map_size_y = 104;
        WorldController {
            interactive_object_cache: vec![None; 5000],
            an_int_array_486: vec![0i32; 10000],
            an_int_array_487: vec![0i32; 10000],
            tile_array: vec![None; map_size_z * map_size_x * map_size_y],
            an_int_array_array_array_445: vec![0i32; map_size_z * (map_size_x + 1) * (map_size_y + 1)],
        }
    }
}
