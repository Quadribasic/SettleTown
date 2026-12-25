use bevy::{
    asset::{AssetServer, Handle},
    ecs::{component::Component, entity::Entity, system::Commands},
    image::Image,
    math::{Rect, Vec2},
    prelude::{Name, Sprite, Transform},
};

use super::schema::{ColliderSpec, EntityDefinition, EntityType};

/// Marker component for non-animated static world entities (trees, boulders, props).
#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct StaticEntity;

/// Vertical offset (in world pixels) from the sprite center to its ground contact line
/// for Y-sorting draw order.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq)]
pub struct YSortOffset(pub f32);

/// Axis-aligned bounding box (AABB) collider attached to collidable entities.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Collider {
    /// Offset relative to the entity's `Transform` translation.
    pub offset: Vec2,
    /// Full width and height of the bounding box in world pixels.
    pub size: Vec2,
    /// `true` blocks movement; `false` acts as a non-blocking trigger zone.
    pub solid: bool,
}

impl Collider {
    /// Returns the world-space center of this collider given the entity's position.
    #[allow(dead_code)]
    pub fn world_center(&self, entity_position: Vec2) -> Vec2 {
        entity_position + self.offset
    }

    /// Returns `(min, max)` world-space corners for AABB intersection checks.
    #[allow(dead_code)]
    pub fn world_bounds(&self, entity_position: Vec2) -> (Vec2, Vec2) {
        let center = self.world_center(entity_position);
        let half = self.size * 0.5;
        (center - half, center + half)
    }

    /// Returns `true` if this collider overlaps `other` in world space.
    #[allow(dead_code)]
    pub fn intersects(&self, self_position: Vec2, other: &Collider, other_position: Vec2) -> bool {
        let (a_min, a_max) = self.world_bounds(self_position);
        let (b_min, b_max) = other.world_bounds(other_position);

        a_min.x < b_max.x && a_max.x > b_min.x && a_min.y < b_max.y && a_max.y > b_min.y
    }
}

impl From<&ColliderSpec> for Collider {
    fn from(spec: &ColliderSpec) -> Self {
        Self {
            offset: Vec2::from_array(spec.offset),
            size: Vec2::from_array(spec.size),
            solid: spec.solid,
        }
    }
}

/// Spawns a Bevy entity from a loaded `EntityDefinition` at the given 2D world position.
#[allow(dead_code)]
pub fn spawn_entity_from_definition(
    commands: &mut Commands,
    asset_server: &AssetServer,
    definition: &EntityDefinition,
    position: Vec2,
) -> Entity {
    let image: Handle<Image> = asset_server.load(definition.sprite.path.clone());

    let mut sprite = Sprite::from_image(image);
    sprite.custom_size = Some(Vec2::from_array(definition.sprite.render_size));

    if let Some([x, y, w, h]) = definition.sprite.region {
        sprite.rect = Some(Rect::new(
            x as f32,
            y as f32,
            (x + w) as f32,
            (y + h) as f32,
        ));
    }

    let mut entity_commands = commands.spawn((
        Name::new(definition.display_name.clone()),
        sprite,
        Transform::from_translation(position.extend(0.0)),
        YSortOffset(definition.sprite.y_sort_offset),
    ));

    match definition.entity_type {
        EntityType::Static => {
            entity_commands.insert(StaticEntity);
        }
    }

    if let Some(collider_spec) = &definition.collider {
        entity_commands.insert(Collider::from(collider_spec));
    }

    entity_commands.id()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{
        app::{App, TaskPoolPlugin},
        asset::{AssetApp, AssetPlugin},
        ecs::system::{Res, RunSystemOnce},
    };

    const TREE_JSON: &str = r#"{
        "schema_version": 1,
        "id": "deciduous_tree",
        "display_name": "Deciduous Tree",
        "entity_type": "static",
        "sprite": {
            "path": "sprites/world/static/deciduous-tree.png",
            "render_size": [192.0, 192.0],
            "y_sort_offset": -76.0
        },
        "collider": {
            "shape": "aabb",
            "offset": [0.0, -76.0],
            "size": [44.0, 24.0],
            "solid": true
        },
        "tags": ["flora", "tree"]
    }"#;

    const WILDFLOWER_JSON: &str = r#"{
        "schema_version": 1,
        "id": "wildflower_patch",
        "display_name": "Wildflower Patch",
        "entity_type": "static",
        "sprite": {
            "path": "sprites/world/static/wildflower.png",
            "render_size": [32.0, 32.0],
            "y_sort_offset": -12.0,
            "region": [64, 32, 32, 32]
        },
        "collider": null,
        "tags": ["flora", "decorative"]
    }"#;

    fn test_app() -> App {
        let mut app = App::new();
        app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
            .init_asset::<Image>();
        app
    }

    #[test]
    fn spawns_static_entity_with_collider_and_dimensions() {
        let mut app = test_app();
        let def = EntityDefinition::from_json_str(TREE_JSON).expect("valid tree JSON");
        let spawn_pos = Vec2::new(120.0, -45.0);

        let entity = app
            .world_mut()
            .run_system_once(
                move |mut commands: Commands, asset_server: Res<AssetServer>| {
                    spawn_entity_from_definition(&mut commands, &asset_server, &def, spawn_pos)
                },
            )
            .expect("spawn system should run");

        let entity_ref = app.world().entity(entity);

        let transform = entity_ref.get::<Transform>().expect("missing Transform");
        assert_eq!(transform.translation, Vec2::new(120.0, -45.0).extend(0.0));

        let sprite = entity_ref.get::<Sprite>().expect("missing Sprite");
        assert_eq!(sprite.custom_size, Some(Vec2::new(192.0, 192.0)));
        assert_eq!(sprite.rect, None);

        assert_eq!(entity_ref.get::<YSortOffset>(), Some(&YSortOffset(-76.0)));
        assert!(entity_ref.contains::<StaticEntity>());

        let collider = entity_ref.get::<Collider>().expect("missing Collider");
        assert_eq!(collider.offset, Vec2::new(0.0, -76.0));
        assert_eq!(collider.size, Vec2::new(44.0, 24.0));
        assert!(collider.solid);
    }

    #[test]
    fn spawns_decorative_prop_without_collider_and_maps_region() {
        let mut app = test_app();
        let def = EntityDefinition::from_json_str(WILDFLOWER_JSON).expect("valid prop JSON");

        let entity = app
            .world_mut()
            .run_system_once(
                move |mut commands: Commands, asset_server: Res<AssetServer>| {
                    spawn_entity_from_definition(&mut commands, &asset_server, &def, Vec2::ZERO)
                },
            )
            .expect("spawn system should run");

        let entity_ref = app.world().entity(entity);

        assert!(entity_ref.contains::<StaticEntity>());
        assert!(
            entity_ref.get::<Collider>().is_none(),
            "decorative prop should not have a Collider component"
        );

        let sprite = entity_ref.get::<Sprite>().expect("missing Sprite");
        assert_eq!(sprite.custom_size, Some(Vec2::new(32.0, 32.0)));
        assert_eq!(sprite.rect, Some(Rect::new(64.0, 32.0, 96.0, 64.0)));
    }

    #[test]
    fn collider_blocks_tree_trunk_but_allows_walking_behind_canopy() {
        let player_collider = Collider {
            offset: Vec2::new(0.0, -24.0),
            size: Vec2::new(28.0, 14.0),
            solid: true,
        };
        let tree_collider = Collider {
            offset: Vec2::new(0.0, -76.0),
            size: Vec2::new(44.0, 24.0),
            solid: true,
        };
        let tree_pos = Vec2::ZERO;

        // Player feet positioned directly inside the trunk collider at y = -76
        let colliding_player_pos = Vec2::new(0.0, -52.0);
        assert!(player_collider.intersects(colliding_player_pos, &tree_collider, tree_pos));

        // Player standing behind the upper canopy (above trunk)
        let behind_canopy_pos = Vec2::new(0.0, 20.0);
        assert!(!player_collider.intersects(behind_canopy_pos, &tree_collider, tree_pos));
    }
}
