use bevy::prelude::*;

use super::{
    animation::{
        execute_animations_indefinite, AnimationConfig, PLAYER_MOVEMENT_SPEED,
        SPRITE_FRAMES_PER_ROW,
    },
    camera::{CameraSetupEvent, OverheadMapCamera, ViewportWorldSize},
    player_character::{PlayerCharacter, PLAYER_CHARACTER_RUN_FPS, PLAYER_CHARACTER_WALK_FPS},
};

use crate::{
    components::sprites::Direction, entities::Collider, resources::world::WorldCoordinates,
};

// /// A query for assets that apparel pieces for a character. These have a direction and a
// /// texture atlas from which the sprites are retrieved. They are children of the character asset.
// type ApparelQuery<'a> = (&'a Parent, &'a mut Direction, &'a mut TextureAtlas);

/// A query for assets that are cameras in the scene. This returns THE COMPONENTS we want
/// to manipulate, in this case on the Camera entity.
type CameraQuery<'a> = (&'a mut Camera, &'a mut Transform, &'a GlobalTransform);

/// A filter for cameras that are the overhead map camera, but not the player character.
/// Filters are like the WHERE clause of a SQL query. They filter out entities that don't match the
/// criteria. It tells us WHICH entities we want to manipulate, in this case, the camera Entity.
type CameraFilter = (With<OverheadMapCamera>, Without<PlayerCharacter>);

/// A query for assets that are colliders in the scene. This returns the components we want to
/// manipulate, in this case on the Collider entity.
type WorldColliderQuery<'a> = (&'a Transform, &'a Collider);

/// A filter for colliders that are not the player character and not the overhead map camera.
type WorldColliderFilter = (Without<PlayerCharacter>, Without<OverheadMapCamera>);

/// Components fetched for the player character to update facing, movement, sprite atlas, animation,
/// and collision checks.
type PlayerQuery<'a> = (
    &'a mut Direction,
    &'a mut Transform,
    &'a mut Sprite,
    &'a mut AnimationConfig,
    &'a Collider,
);

/// Returns `true` if placing `player_collider` at `candidate_pos` overlaps any solid collider.
fn collides_with_solid(
    candidate_pos: Vec2,
    player_collider: &Collider,
    colliders: &Query<WorldColliderQuery, WorldColliderFilter>,
) -> bool {
    colliders.iter().any(|(transform, collider)| {
        collider.solid
            && player_collider.intersects(candidate_pos, collider, transform.translation.truncate())
    })
}

/// A resource that tracks whether or not the input system is active. When we receive a
/// `CameraSetupEvent`, we'll set this to `true`, which will enable the keyboard input
/// system.
#[derive(Resource, Default, PartialEq)]
pub struct InputSystemState {
    pub is_active: bool,
}

// XXX_jwir3: This should be broken out into several systems. The function is too long and
// complex.
fn keyboard_input_system(
    keyboard_input: Res<ButtonInput<KeyCode>>,
    mut camera: Single<CameraQuery, CameraFilter>,
    player_char: Single<PlayerQuery, With<PlayerCharacter>>,
    colliders: Query<WorldColliderQuery, WorldColliderFilter>,
    world_coords: Res<WorldCoordinates>,
    viewport_size: Res<ViewportWorldSize>,
) {
    if keyboard_input.pressed(KeyCode::KeyQ) {
        std::process::exit(0);
    }

    let (mut direction, mut transform, mut sprite, mut anim_config, player_collider) =
        player_char.into_inner();

    let mut shift_multiplier = 1.0;

    // If we have the SHIFT key pressed, then we'll increase the rate of transition rate.
    if keyboard_input.pressed(KeyCode::ShiftLeft) || keyboard_input.pressed(KeyCode::ShiftRight) {
        shift_multiplier = 10.0;
        anim_config.fps = PLAYER_CHARACTER_RUN_FPS;
    } else {
        anim_config.fps = PLAYER_CHARACTER_WALK_FPS;
    }

    let player_char_original_pos = transform.translation;
    let step = shift_multiplier * PLAYER_MOVEMENT_SPEED;

    let mut delta_x = 0.0;
    let mut delta_y = 0.0;

    // Update the player character's facing direction and desired movement delta.
    // XXX_jwir3: The side position of the player character sprite should
    // override the north/south position when two directional keys are
    // pressed, moving the character diagonally.
    if [KeyCode::ArrowRight, KeyCode::KeyD]
        .iter()
        .any(|&key| keyboard_input.pressed(key))
    {
        *direction = Direction::East;
        delta_x += step;
    } else if [KeyCode::ArrowLeft, KeyCode::KeyA]
        .iter()
        .any(|&key| keyboard_input.pressed(key))
    {
        *direction = Direction::West;
        delta_x -= step;
    }

    if [KeyCode::ArrowUp, KeyCode::KeyW]
        .iter()
        .any(|&key| keyboard_input.pressed(key))
    {
        *direction = Direction::North;
        delta_y += step;
    } else if [KeyCode::ArrowDown, KeyCode::KeyS]
        .iter()
        .any(|&key| keyboard_input.pressed(key))
    {
        *direction = Direction::South;
        delta_y -= step;
    }

    // Resolve X and Y axes independently so diagonal movement slides along colliders.
    let mut resolved = player_char_original_pos;

    if delta_x != 0.0 {
        let candidate_x =
            (resolved.x + delta_x).clamp(world_coords.get_min_x(), world_coords.get_max_x());
        if !collides_with_solid(
            Vec2::new(candidate_x, resolved.y),
            player_collider,
            &colliders,
        ) {
            resolved.x = candidate_x;
        }
    }

    if delta_y != 0.0 {
        let candidate_y =
            (resolved.y + delta_y).clamp(world_coords.get_min_y(), world_coords.get_max_y());
        if !collides_with_solid(
            Vec2::new(resolved.x, candidate_y),
            player_collider,
            &colliders,
        ) {
            resolved.y = candidate_y;
        }
    }

    // Set the sprite's translation
    transform.translation = resolved;

    // Derive camera movement from actual displacement so the camera stops when blocked.
    let mut horizontal_camera_movement = resolved.x - player_char_original_pos.x;
    let mut vertical_camera_movement = resolved.y - player_char_original_pos.y;

    let is_moving = [
        KeyCode::ArrowRight,
        KeyCode::ArrowLeft,
        KeyCode::ArrowUp,
        KeyCode::ArrowDown,
        KeyCode::KeyW,
        KeyCode::KeyA,
        KeyCode::KeyS,
        KeyCode::KeyD,
    ]
    .iter()
    .any(|key| keyboard_input.pressed(*key));

    anim_config.should_run_animation = is_moving;

    // Also update the animation for the direction the player is facing
    let row = direction.to_row();
    let first_index = row * SPRITE_FRAMES_PER_ROW;
    let last_index = first_index + (SPRITE_FRAMES_PER_ROW - 1);

    anim_config.first_sprite_index = first_index;
    anim_config.last_sprite_index = last_index;

    if let Some(atlas) = &mut sprite.texture_atlas {
        if atlas.index < first_index || atlas.index > last_index {
            atlas.index = first_index;
        }
    }

    // Update the camera
    // Only move the camera until the left edge aligns with the left edge of the world, the
    // right edge aligns with the right edge of the world, the top edge aligns with the
    // top edge of the world, or the bottom edge aligns with the bottom edge of the
    // world.
    let viewport_half_width = viewport_size.width / 2.0;
    let viewport_half_height = viewport_size.height / 2.0;

    // If the player is moving _towards_ the center of the viewport, then we don't want to
    // move the camera.
    let viewport_center_world = camera
        .0
        .ndc_to_world(camera.2, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();

    let distance_to_center_before_move = (player_char_original_pos - viewport_center_world).abs();
    let distance_to_center_after_move = (transform.translation - viewport_center_world).abs();

    if distance_to_center_before_move.x > distance_to_center_after_move.x {
        horizontal_camera_movement = 0.0;
    }

    if distance_to_center_before_move.y > distance_to_center_after_move.y {
        vertical_camera_movement = 0.0;
    }

    camera.1.translation = Vec3::new(
        f32::max(
            f32::min(
                camera.1.translation.x + horizontal_camera_movement,
                world_coords.get_max_x() - viewport_half_width,
            ),
            world_coords.get_min_x() + viewport_half_width,
        ),
        f32::max(
            f32::min(
                camera.1.translation.y + vertical_camera_movement,
                world_coords.get_max_y() - viewport_half_height,
            ),
            world_coords.get_min_y() + viewport_half_height,
        ),
        camera.1.translation.z,
    );
}

pub struct SettleTownInputPlugin<S: States> {
    pub enabled_state: S,
}

/// A system that looks for the `CameraSetupEvent` and sets the `InputSystemState` to `true`
/// when it is received.
fn setup_input_system(
    mut input_state: ResMut<InputSystemState>,
    mut camera_setup_events: EventReader<CameraSetupEvent>,
) {
    for _ in camera_setup_events.read() {
        input_state.is_active = true;
    }
}

impl<S: States> Plugin for SettleTownInputPlugin<S> {
    fn build(&self, app: &mut App) {
        app.init_resource::<InputSystemState>()
            .add_systems(Update, setup_input_system)
            .add_systems(
                Update,
                keyboard_input_system
                    .before(execute_animations_indefinite)
                    .run_if(in_state(self.enabled_state.clone()))
                    .run_if(resource_exists_and_equals(InputSystemState {
                        is_active: true,
                    })),
            );
    }
}

// fn enable_keyboard_input_system(
//     &self,
//     app: &mut App,
//     mut camera_setup_event: EventReader<CameraSetupEvent>,
// ) {
//     app.add_systems(
//         Update,
//         keyboard_input_system
//             .before(execute_animations_indefinite)
//             .run_if(in_state(self.enabled_state.clone())),
//     );
// }

// fn update_child_directions(
//     parent_query: Query<&Direction, With<PlayerCharacter>>,
//     mut child_query: Query<ApparelQuery, (With<Apparel>, Without<PlayerCharacter>)>,
// ) {
//     // XXX_jwir3: We'll need to make sure that we iterate through _all_ apparel once we have
//     // multiple possible pieces.
//     let player_char_direction = parent_query.single();
//     let child = child_query.get_single_mut();
//     if let Ok(mut child_val) = child {
//         *child_val.1 = player_char_direction.clone();
//         child_val.2.index = player_char_direction.clone() as usize;
//     }
//     // for mut child in child_query.iter_mut() {
//     //     child.1 = player_char_direction.clone();
//     //     child.2 = TextureAtlas {
//     //         layout: child.2.layout,
//     //         index: (*player_char_direction) as usize,
//     //     };
//     //     // child.2.index = (*player_char_direction) as usize;
//     //     info!("Apparel facing direction is now: {:?}", child.1);
//     // }

//     // // get the properties of each squad
//     // for (squad_dmg, children) in q_parent.iter() {
//     //     // `children` is a collection of Entity IDs
//     //     for &child in children.iter() {
//     //         // get the health of each child unit
//     //         let health = q_child.get(child);

//     //         // do something
//     //     }
//     // }
// }
