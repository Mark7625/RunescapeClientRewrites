// Ports of the scene::object package's tiny scene-placement records (GroundDecoration.java,
// GroundItemTile.java, WallDecoration.java, Wall.java) plus InteractiveObject.java. Each one
// just records a position plus a reference to the thing actually drawn there - Java's `Animable`
// is a polymorphic 3D-renderable (Model, Player, NPC, a GameObject wrapper, ...); since nothing
// yet owns the real scene graph that would populate these (WorldController/Region - see
// AGENTS.md), the renderable slot is `Option<()>` for now, matching the placeholder convention
// scene.rs already uses for WorldController's own unpopulated arrays.

#[derive(Clone)]
pub struct GroundDecoration {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub renderable: Option<()>,
    pub uid: i32,
    pub obj_conf: i8,
}

#[derive(Clone)]
pub struct GroundItemTile {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub first_ground_item: Option<()>,
    pub second_ground_item: Option<()>,
    pub third_ground_item: Option<()>,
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
    pub renderable: Option<()>,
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
    pub primary: Option<()>,
    pub secondary: Option<()>,
    pub uid: i32,
    pub obj_conf: i8,
}

#[derive(Clone)]
pub struct InteractiveObject {
    pub z: i32,
    pub world_z: i32,
    pub world_x: i32,
    pub world_y: i32,
    pub renderable: Option<()>,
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
