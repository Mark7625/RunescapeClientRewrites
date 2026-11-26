// Ports of the scene::object package's tiny scene-placement records. `renderable` holds the real
// Animable (Model or GameObject - see model.rs's AnimableKind) built at placement time in
// region.rs. GroundItemTile's three ground-item slots stay untyped-but-real `Option<Animable>`
// too, even though nothing constructs one yet - dynamic ground items are a separate, later
// wiring (World's own opcode-driven ground_items list, not Region's static object placement).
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

// Unlike Wall/WallDecoration/GroundDecoration (each always owned by exactly one tile slot),
// one InteractiveObject can be registered on up to several tiles at once (any object wider than
// 1x1 - see WorldController::add_entity_c's placement loop). Java shares one object reference
// across every tile slot it occupies; Tile/WorldController store `Rc<RefCell<InteractiveObject>>`
// instead of a bare value for the same reason - so that stepping its animation or stamping its
// per-frame dedup generation (an_int_528) through any one slot is visible through every other
// slot the same object is registered under, instead of silently diverging per-tile copies.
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
