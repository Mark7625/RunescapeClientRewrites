// Stub for the unported 3D triangle-rasterization pipeline (see AGENTS.md - the Model class and
// Rasterizer's 3D draw path are out of scope for now). Kept as a real type with the real method
// signatures so callers (RSInterface::get_animated_model, drawInterface's type-6 branch, and the
// definition classes' model getters) stay structurally identical to Java and a real
// implementation can be dropped in later.
pub struct Model;

impl Model {
    pub fn render_single(&self, _rotation_y: i32, _rotation_z: i32, _rotation_x_w: i32, _translation_x: i32, _translation_y: i32, _translation_z: i32) {}

    // Model.getModel()/Model.isCached() - always "nothing loaded yet" since there's no on-demand
    // model cache behind this stub.
    pub fn get_model(_id: i32) -> Option<Model> {
        None
    }

    pub fn is_cached(_id: i32) -> bool {
        true
    }

    pub fn recolour(&mut self, _target_colour: i32, _replacement_colour: i32) {}

    pub fn translate(&mut self, _x: i32, _y: i32, _z: i32) {}

    pub fn scale_t(&mut self, _x: i32, _z: i32, _y: i32) {}

    pub fn apply_lighting(&mut self, _ambient: i32, _contrast: i32, _x: i32, _y: i32, _z: i32, _flag: bool) {}
}
