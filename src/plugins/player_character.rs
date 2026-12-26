use bevy::{
    app::Plugin,
    asset::{AssetServer, Assets, Handle},
    image::Image,
    log::info,
    math::{UVec2, Vec3},
    prelude::{
        Commands, Component, OnEnter, Res, ResMut, Sprite, TextureAtlas, TextureAtlasLayout,
        Transform, Vec2,
    },
};

use bevy_state::state::States;

use crate::{
    components::{
        animation::AnimationConfig,
        sprites::{Direction, DirectionalSprite, DirectionalSpriteBundle, SPRITE_FRAMES_PER_ROW},
    },
    entities::{Collider, YSortOffset},
    plugins::layer::WorldLayer,
    resources::world::PlayerSpawn,
};

pub const PLAYER_CHARACTER_WALK_FPS: u8 = 10;
pub const PLAYER_CHARACTER_RUN_FPS: u8 = 100;

#[allow(dead_code)]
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
    player_spawn: Option<Res<PlayerSpawn>>,
) {
    info!("Spawning player character entity");

    // 8 columns x 4 rows, 352x352 per tile (2816x1408 total image)
    // let layout = TextureAtlasLayout::from_grid(UVec2::splat(352), 8, 4, None, None);

    let walkcycle_image: Handle<Image> = asset_server
        .load("sprites/animated/badlands_bart_spritesheet_walkcycle_generated.png");

    // 8 columns x 4 rows, 352x352 per tile (2816x1408 total image)
    let layout = TextureAtlasLayout::from_grid(UVec2::splat(352), 8, 4, None, None);
    let texture_atlas_layout = texture_atlas_layouts.add(layout);

    let player_char_facing = Direction::default();
    let row_start = player_char_facing.to_row() * SPRITE_FRAMES_PER_ROW;
    let pc_animation = AnimationConfig::new(
        row_start + 1,
        row_start + (SPRITE_FRAMES_PER_ROW - 1),
        PLAYER_CHARACTER_WALK_FPS,
    )
    .with_idle(row_start);

    let mut player_character_sprite = Sprite::from_atlas_image(
        walkcycle_image,
        TextureAtlas {
            layout: texture_atlas_layout.clone(),
            index: pc_animation.idle_sprite_index,
        },
    );

    // Display the 352x352 atlas tile at 64x64 without altering Transform scale
    player_character_sprite.custom_size = Some(Vec2::splat(64.0));

    let spawn_pos = player_spawn.map_or(Vec2::ZERO, |spawn| spawn.world_position);
    let player_character_transform =
        Transform::from_scale(Vec3::splat(1.0)).with_translation(spawn_pos.extend(1.0));

    let pc_character_directional_bundle = DirectionalSpriteBundle::new(
        player_character_sprite,
        player_character_transform,
        player_char_facing,
    );

    // Inside spawn_player_character_entity:
    let player_collider = Collider {
        offset: Vec2::new(0.0, -24.0),
        size: Vec2::new(28.0, 14.0),
        solid: true,
    };

    let bundle = (
        PlayerCharacter,
        pc_character_directional_bundle.clone(),
        pc_animation,
        DirectionalSprite,
        player_collider,
        YSortOffset(-24.0),
        WorldLayer::Entity,
    );

    let _player_character_entity = commands.spawn(bundle).id();
}
