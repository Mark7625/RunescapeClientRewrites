use crate::definition::{ItemDefinitionIndex, item_definition};
use crate::model::Model;

#[derive(Default)]
pub struct Item {
    pub item_id: i32,
    pub x: i32,
    pub y: i32,
    pub item_count: i32,
}

impl Item {
    pub fn get_rotated_model(&self, index: &ItemDefinitionIndex) -> Option<Model> {
        let definition = index.get_definition(self.item_id);
        item_definition::get_amount_model(index, &definition, self.item_count)
    }
}
