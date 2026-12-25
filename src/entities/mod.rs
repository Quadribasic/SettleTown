pub mod loader;
pub mod schema;
pub mod spawner;

pub use loader::EntityAssetPlugin;

#[allow(unused_imports)]
pub use spawner::{spawn_entity_from_definition, Collider, StaticEntity, YSortOffset};
