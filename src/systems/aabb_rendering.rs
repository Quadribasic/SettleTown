use bevy::{
    gizmos::gizmos::Gizmos,
    input::ButtonInput,
    log::info,
    prelude::{Color, KeyCode, Query, Res, ResMut, Transform},
};

use crate::{entities::Collider, resources::config::SettleTownConfig};

/// Toggles AABB debug gizmo rendering at runtime when pressing `B`.
#[allow(dead_code)]
pub fn toggle_aabb_rendering(
    keyboard_input: Res<ButtonInput<KeyCode>>,
    mut config: ResMut<SettleTownConfig>,
) {
    if keyboard_input.just_pressed(KeyCode::KeyB) {
        config.base_config.world.enable_aabbs = !config.base_config.world.enable_aabbs;
        info!(
            "AABB debug rendering: {}",
            if config.base_config.world.enable_aabbs {
                "enabled"
            } else {
                "disabled"
            }
        );
    }
}

/// Draws 2D AABB gizmos for all entities with a `Collider` when `world.enable_aabbs` is true.
#[allow(dead_code)]
pub fn draw_collider_aabbs(
    mut gizmos: Gizmos,
    query: Query<(&Transform, &Collider)>,
    config: Res<SettleTownConfig>,
) {
    if !config.base_config.world.enable_aabbs {
        return;
    }

    for (transform, collider) in query.iter() {
        let center = collider.world_center(transform.translation.truncate());
        let color = if collider.solid {
            Color::srgb(0.0, 1.0, 0.0)
        } else {
            Color::srgb(1.0, 0.85, 0.0)
        };

        gizmos.rect_2d(center, collider.size, color);
    }
}
