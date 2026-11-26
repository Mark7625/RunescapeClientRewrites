use crate::definition::{item_definition, ItemDefinitionIndex};
use crate::model::Model;

// Port of Item.java - a ground item instance (position + stack size), as opposed to
// definition::ItemDefinition which is the shared per-id config record.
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
