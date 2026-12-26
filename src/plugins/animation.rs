use bevy::{
    app::{Plugin, Update},
    ecs::schedule::IntoScheduleConfigs,
    log::debug,
    prelude::{Query, Res, Sprite},
    time::Time,
};
use bevy_state::{condition::in_state, state::States};

use crate::components::animation::AnimationConfig;

pub struct SettleTownSpriteAnimatorPlugin<S: States> {
    pub enabled_state: S,
}

impl<S: States> Plugin for SettleTownSpriteAnimatorPlugin<S> {
    fn build(&self, app: &mut bevy::prelude::App) {
        app.add_systems(
            Update,
            execute_animations_indefinite.run_if(in_state(self.enabled_state.clone())),
        );
    }
}

pub fn execute_animations_indefinite(
    time: Res<Time>,
    mut query: Query<(&mut AnimationConfig, &mut Sprite)>,
) {
    for (mut config, mut sprite) in &mut query {
        if config.should_run_animation {
            config.frame_timer.tick(time.delta());

            if config.frame_timer.just_finished() {
                if let Some(atlas) = &mut sprite.texture_atlas {
                    let prev = atlas.index;
                    if atlas.index < config.first_sprite_index
                        || atlas.index >= config.last_sprite_index
                    {
                        atlas.index = config.first_sprite_index;
                    } else {
                        atlas.index += 1;
                    }
                    debug!(
                        "Updating frame from {} to {} (bounds: {}..={})",
                        prev, atlas.index, config.first_sprite_index, config.last_sprite_index
                    );
                    config.frame_timer = AnimationConfig::timer_from_fps(config.fps);
                }
            }
        } else if let Some(atlas) = &mut sprite.texture_atlas {
            atlas.index = config.first_sprite_index;
        }
    }
}
