pub struct CollisionMap {
    pub clipping_data: Vec<Vec<i32>>,
}

impl CollisionMap {
    pub fn new() -> Self {
        let width = 104;
        let height = 104;
        let mut clipping_data = vec![vec![0i32; height]; width];
        for x in 0..width {
            for y in 0..height {
                if x == 0 || y == 0 || x == width - 1 || y == height - 1 {
                    clipping_data[x][y] = 0xffffff;
                } else {
                    clipping_data[x][y] = 0x1000000;
                }
            }
        }
        CollisionMap { clipping_data }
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
