use std::ops::{Deref, DerefMut};

use super::entity::Entity;

#[derive(Default)]
pub struct Npc {
    pub entity: Entity,
    // Like Player::npc_appearance, this is the definition id rather than a resolved
    // EntityDefinition reference (see player.rs for why).
    pub npc_definition: Option<i32>,
}

impl Deref for Npc {
    type Target = Entity;
    fn deref(&self) -> &Entity {
        &self.entity
    }
}

impl DerefMut for Npc {
    fn deref_mut(&mut self) -> &mut Entity {
        &mut self.entity
    }
}

impl Npc {
    pub fn new() -> Self {
        Npc { entity: Entity::new(), npc_definition: None }
    }
}
