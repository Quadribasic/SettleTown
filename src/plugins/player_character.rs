use bevy::{
    app::Plugin,
    asset::{AssetServer, Assets, Handle},
    gizmos::gizmos::Gizmos,
    image::Image,
    log::info,
    math::{UVec2, Vec3},
    prelude::{
        Color, Commands, Component, OnEnter, Query, Res, ResMut, Sprite, TextureAtlas,
        TextureAtlasLayout, Transform, Update, Vec2, With,
    },
};

use bevy_state::state::States;

use crate::{
    components::sprites::{Direction, DirectionalSprite, DirectionalSpriteBundle},
    plugins::animation::AnimationConfig,
    resources::config::SettleTownConfig, // resources::config::SettleTownConfig,
};

pub const PLAYER_CHARACTER_WALK_FPS: u8 = 10;
pub const PLAYER_CHARACTER_RUN_FPS: u8 = 100;
const FRAMES_PER_ROW: usize = 8;

pub struct SettleTownPlayerCharacterPlugin<S: States> {
    pub enabled_state: S,
}

impl<S: States> Plugin for SettleTownPlayerCharacterPlugin<S> {
    fn build(&self, app: &mut bevy::prelude::App) {
        app.add_systems(
            OnEnter(self.enabled_state.clone()),
            spawn_player_character_entity,
        );
        app.add_systems(Update, draw_player_character_aabb);
    }
}

#[derive(Component, Debug)]
pub struct PlayerCharacter;

// impl PlayerCharacter {
//     pub fn new(hat_entity_path: &str) -> Self {
//         PlayerCharacter {
//             hat_apparel_entity_path: String::from(hat_entity_path),
//         }
//     }
// }

fn spawn_player_character_entity(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut texture_atlas_layouts: ResMut<Assets<TextureAtlasLayout>>,
) {
    info!("Spawning player character entity");

    let walkcycle_image: Handle<Image> = asset_server
        .load("custom/sprites/people/badlands_bart_spritesheet_walkcycle_generated.png");

    // 8 columns x 4 rows, 352x352 per tile (2816x1408 total image)
    let layout = TextureAtlasLayout::from_grid(UVec2::splat(352), 8, 4, None, None);

    let walkcycle_image: Handle<Image> = asset_server
        .load("custom/sprites/people/badlands_bart_spritesheet_walkcycle_generated.png");

    // 8 columns x 4 rows, 352x352 per tile (2816x1408 total image)
    let layout = TextureAtlasLayout::from_grid(UVec2::splat(352), 8, 4, None, None);
    let texture_atlas_layout = texture_atlas_layouts.add(layout);

    let player_char_facing = Direction::default();
    let row = player_char_facing.to_row();
    let first_index = row * crate::plugins::animation::SPRITE_FRAMES_PER_ROW;
    let last_index = first_index + (crate::plugins::animation::SPRITE_FRAMES_PER_ROW - 1);

    // 8 frames per walkcycle animation (indices 0..=7, 8..=15, 16..=23, 24..=31)
    let pc_animation = AnimationConfig::new(first_index, last_index, PLAYER_CHARACTER_WALK_FPS);

    let mut player_character_sprite = Sprite::from_atlas_image(
        walkcycle_image,
        TextureAtlas {
            layout: texture_atlas_layout.clone(),
            index: pc_animation.first_sprite_index,
        },
    );
    // Display the 352x352 atlas tile at 64x64 without altering Transform scale
    player_character_sprite.custom_size = Some(Vec2::splat(64.0));

    let player_character_transform =
        Transform::from_scale(Vec3::splat(1.0)).with_translation(Vec3::new(0.0, 0.0, 1.0));

    let pc_character_directional_bundle = DirectionalSpriteBundle::new(
        player_character_sprite,
        player_character_transform,
        player_char_facing,
    );

    let bundle = (
        PlayerCharacter,
        pc_character_directional_bundle.clone(),
        pc_animation,
        DirectionalSprite,
    );

    let _player_character_entity = commands.spawn(bundle).id();
}

fn draw_player_character_aabb(
    mut gizmos: Gizmos,
    query: Query<&Transform, With<PlayerCharacter>>,
    config: Res<SettleTownConfig>,
) {
    // If we don't have AABBs enabled, then don't draw them.
    if !config.base_config.world.enable_aabbs {
        return;
    }

    for transform in query.iter() {
        // The player sprite is 64x64, centered at its translation
        let size = Vec2::new(64.0, 64.0);
        let min = transform.translation.truncate() - size / 2.0;
        // let max = transform.translation.truncate() + size / 2.0;
        gizmos.rect_2d(min + size / 2.0, size, Color::srgb(0.0, 1.0, 0.0));
    }
}
