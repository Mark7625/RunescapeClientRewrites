// Stub for the unported 3D triangle-rasterization pipeline (see AGENTS.md - the Model class and
// Rasterizer's 3D draw path are out of scope for now, listed separately in README.md as a
// 900+-line class). Kept as a real type with the real method/field surface so callers
// (RSInterface::get_animated_model, drawInterface's type-6 branch, and the definition classes'
// model getters) can be written in full - every one of those callers is ported faithfully, with
// only the leaf calls into this stub (get_model/is_cached, and the no-op transform methods)
// standing in for the real 3D pipeline.
#[derive(Default, Clone)]
pub struct Model {
    pub model_height: i32,
    pub single_tile: bool,
    pub triangle_skin: Option<Vec<i32>>,
    pub vertex_skin: Option<Vec<i32>>,
    pub an_int_1654: i32,
    pub vertex_count: i32,
    pub vertices_x: Vec<i32>,
    pub vertices_y: Vec<i32>,
    pub vertices_z: Vec<i32>,
}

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

    // Port of Model's multi-submodel merge constructor (`new Model(modelCount, models)`) at the
    // call-site level: callers build the same "array with possibly-missing entries" shape Java
    // does (pushing whatever Model::get_model returned, null or not) and hand it here. The real
    // geometry merge is Model-internal and out of scope, so this just returns a fresh default
    // Model - matching Java's guarantee that this constructor always produces a non-null Model,
    // never an Option.
    pub fn new_merged(_models: &[Option<Model>]) -> Model {
        Model::default()
    }

    // Model's other two "wrap/copy an existing Model with some flags" constructors
    // (`Model(boolean, boolean, boolean, Model)` and `Model(boolean, boolean, Model)`) - same
    // "always succeeds, real geometry work is Model-internal" reasoning as new_merged above.
    pub fn new_transformed(_flag_a: bool, _flag_b: bool, _flag_c: bool, _source: &Model) -> Model {
        Model::default()
    }

    pub fn new_adjusted(_flag_a: bool, _flag_b: bool, _source: &Model) -> Model {
        Model::default()
    }

    pub fn mirror(&mut self) {}

    pub fn recolour(&mut self, _target_colour: i32, _replacement_colour: i32) {}

    pub fn translate(&mut self, _x: i32, _y: i32, _z: i32) {}

    pub fn scale_t(&mut self, _x: i32, _z: i32, _y: i32) {}

    pub fn apply_lighting(&mut self, _ambient: i32, _contrast: i32, _x: i32, _y: i32, _z: i32, _flag: bool) {}

    pub fn create_bones(&mut self) {}

    pub fn apply_transformation(&mut self, _frame_id: i32) {}

    pub fn rotate_90_degrees(&mut self) {}

    pub fn rotate_x(&mut self, _angle: i32) {}

    pub fn calculate_diagonals(&mut self) {}

    pub fn normalise(&mut self) {}

    pub fn replace_with_model(&mut self, _model: &Model, _flag: bool) {}

    pub fn mix_animation_frames(&mut self, _flow_control: Option<&[i32]>, _frame_id_2: i32, _frame_id_1: i32) {}
}
