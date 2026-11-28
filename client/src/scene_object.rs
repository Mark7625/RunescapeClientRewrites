use crate::model::Animable;

#[derive(Clone)]
pub struct GroundDecoration {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub renderable: Option<Animable>,
    pub uid: i32,
    pub obj_conf: i8,
}

#[derive(Clone)]
pub struct GroundItemTile {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub first_ground_item: Option<Animable>,
    pub second_ground_item: Option<Animable>,
    pub third_ground_item: Option<Animable>,
    pub uid: i32,
    pub an_int_52: i32,
}

#[derive(Clone)]
pub struct WallDecoration {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub config_bits: i32,
    pub face: i32,
    pub renderable: Option<Animable>,
    pub uid: i32,
    pub obj_conf: i8,
}

#[derive(Clone)]
pub struct Wall {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub orientation: i32,
    pub orientation2: i32,
    pub primary: Option<Animable>,
    pub secondary: Option<Animable>,
    pub uid: i32,
    pub obj_conf: i8,
}

// Stored as `Rc<RefCell<InteractiveObject>>` since one can span several tiles at once.
pub struct InteractiveObject {
    pub z: i32,
    pub world_z: i32,
    pub world_x: i32,
    pub world_y: i32,
    pub renderable: Option<Animable>,
    pub rotation: i32,
    pub tile_left: i32,
    pub tile_right: i32,
    pub tile_top: i32,
    pub tile_bottom: i32,
    pub an_int_527: i32,
    pub an_int_528: i32,
    pub uid: i32,
    pub obj_conf: i8,
}
