use bevy::prelude::*;

use super::{
    animation::execute_animations_indefinite,
    camera::{CameraSetupEvent, OverheadMapCamera, ViewportWorldSize},
    player_character::{PlayerCharacter, PLAYER_CHARACTER_RUN_FPS, PLAYER_CHARACTER_WALK_FPS},
};
use crate::{
    components::{
        animation::AnimationConfig,
        sprites::{Direction, SPRITE_FRAMES_PER_ROW},
    },
    entities::Collider,
    plugins::layer::{WorldLayer, TILE_MAP_TILE_HEIGHT, TILE_MAP_TILE_WIDTH},
    resources::{
        elevation::{Elevation, ElevationMap},
        world::WorldCoordinates,
    },
};

const PLAYER_MOVEMENT_SPEED: f32 = 1.0;
const SHIFT_SPEED_MULTIPLIER: f32 = 10.0;

/// Components fetched for the active scene camera.
type CameraQuery<'a> = (&'a mut Camera, &'a mut Transform, &'a GlobalTransform);

/// Restricts `CameraQuery` to the overhead map camera and proves disjointness from `PlayerCharacter`.
type CameraFilter = (With<OverheadMapCamera>, Without<PlayerCharacter>);

/// Read-only transform, collider, and layer data for world obstacles.
type WorldColliderQuery<'a> = (&'a Transform, &'a Collider, &'a WorldLayer);

/// Excludes the player from `WorldColliderQuery` so it remains disjoint from the player's mutable `Transform`.
type WorldColliderFilter = Without<PlayerCharacter>;

/// Tracks whether the input pipeline is active. Enabled upon receiving `CameraSetupEvent`.
#[derive(Resource, Default, PartialEq)]
pub struct InputSystemState {
    pub is_active: bool,
}

/// Per-frame movement intent and resolved displacement shared across the input pipeline.
#[derive(Resource, Default, Debug)]
struct PlayerMovementFrame {
    delta: Vec2,
    is_moving: bool,
    is_running: bool,
    previous_position: Vec3,
    resolved_displacement: Vec2,
}

pub struct SettleTownInputPlugin<S: States> {
    pub enabled_state: S,
}

impl<S: States> Plugin for SettleTownInputPlugin<S> {
    fn build(&self, app: &mut App) {
        app.init_resource::<InputSystemState>()
            .init_resource::<PlayerMovementFrame>()
            .add_systems(Update, setup_input_system)
            .add_systems(
                Update,
                (
                    handle_exit_input,
                    read_movement_intent,
                    apply_player_movement,
                    sync_player_animation,
                    camera_follow_player,
                )
                    .chain()
                    .before(execute_animations_indefinite)
                    .run_if(in_state(self.enabled_state.clone()))
                    .run_if(resource_exists_and_equals(InputSystemState {
                        is_active: true,
                    })),
            );
    }
}

/// Enables the input pipeline once `CameraSetupEvent` is received.
fn setup_input_system(
    mut input_state: ResMut<InputSystemState>,
    mut camera_setup_events: EventReader<CameraSetupEvent>,
) {
    for _ in camera_setup_events.read() {
        input_state.is_active = true;
    }
}

/// Exits the application when `Q` is pressed.
fn handle_exit_input(keyboard_input: Res<ButtonInput<KeyCode>>) {
    if keyboard_input.pressed(KeyCode::KeyQ) {
        std::process::exit(0);
    }
}

/// Reads movement/run keys, updates player facing `Direction`, and records per-frame intent.
fn read_movement_intent(
    keyboard_input: Res<ButtonInput<KeyCode>>,
    mut direction: Single<&mut Direction, With<PlayerCharacter>>,
    mut movement: ResMut<PlayerMovementFrame>,
) {
    let is_running = keyboard_input.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let multiplier = if is_running {
        SHIFT_SPEED_MULTIPLIER
    } else {
        1.0
    };
    let step = multiplier * PLAYER_MOVEMENT_SPEED;

    let mut delta = Vec2::ZERO;

    if keyboard_input.any_pressed([KeyCode::ArrowRight, KeyCode::KeyD]) {
        **direction = Direction::East;
        delta.x += step;
    } else if keyboard_input.any_pressed([KeyCode::ArrowLeft, KeyCode::KeyA]) {
        **direction = Direction::West;
        delta.x -= step;
    }

    if keyboard_input.any_pressed([KeyCode::ArrowUp, KeyCode::KeyW]) {
        **direction = Direction::North;
        delta.y += step;
    } else if keyboard_input.any_pressed([KeyCode::ArrowDown, KeyCode::KeyS]) {
        **direction = Direction::South;
        delta.y -= step;
    }

    let is_moving = keyboard_input.any_pressed([
        KeyCode::ArrowRight,
        KeyCode::ArrowLeft,
        KeyCode::ArrowUp,
        KeyCode::ArrowDown,
        KeyCode::KeyW,
        KeyCode::KeyA,
        KeyCode::KeyS,
        KeyCode::KeyD,
    ]);

    *movement = PlayerMovementFrame {
        delta,
        is_moving,
        is_running,
        previous_position: Vec3::ZERO,
        resolved_displacement: Vec2::ZERO,
    };
}

/// Returns `true` if placing `player_collider` at `candidate_pos` overlaps any solid collider
/// on the same `WorldLayer`.
fn collides_with_solid(
    candidate_pos: Vec2,
    player_collider: &Collider,
    player_layer: &WorldLayer,
    colliders: &Query<WorldColliderQuery, WorldColliderFilter>,
) -> bool {
    colliders.iter().any(|(transform, collider, other_layer)| {
        other_layer == player_layer
            && collider.solid
            && player_collider.intersects(candidate_pos, collider, transform.translation.truncate())
    })
}

/// Checks whether `player_min..player_max` overlaps the solid bounds of tile `(tx, ty)`
/// ([`Elevation::Water`] or [`Elevation::Hill`]), checking the hill-top box and any
/// south-facing cliff-face box separately so cliff walls stay full-width at inner turns.
fn tile_overlaps_collider(
    elevation_map: &ElevationMap,
    world_coords: &WorldCoordinates,
    tx: usize,
    ty: usize,
    player_min: Vec2,
    player_max: Vec2,
) -> bool {
    let Some(elev) = elevation_map.get(tx, ty) else {
        return false;
    };
    let center = world_coords.tile_to_world_center(tx, ty, TILE_MAP_TILE_WIDTH, TILE_MAP_TILE_HEIGHT);
    let half_w = TILE_MAP_TILE_WIDTH * 0.5;
    let half_h = TILE_MAP_TILE_HEIGHT * 0.5;
    let tile_min_x = center.x - half_w;
    let tile_max_x = center.x + half_w;
    let tile_min_y = center.y - half_h;
    let tile_max_y = center.y + half_h;

    let overlaps = |b_min: Vec2, b_max: Vec2| -> bool {
        player_max.x > b_min.x
            && player_min.x < b_max.x
            && player_max.y > b_min.y
            && player_min.y < b_max.y
    };

    match elev {
        Elevation::Flat => false,
        Elevation::Water => overlaps(Vec2::new(tile_min_x, tile_min_y), Vec2::new(tile_max_x, tile_max_y)),
        Elevation::Hill => {
            let is_hill = |x: isize, y: isize| -> bool {
                x >= 0
                    && y >= 0
                    && elevation_map.get(x as usize, y as usize) == Some(Elevation::Hill)
            };
            let ix = tx as isize;
            let iy = ty as isize;
            let n = is_hill(ix, iy + 1);
            let s = is_hill(ix, iy - 1);
            let w = is_hill(ix - 1, iy);
            let e = is_hill(ix + 1, iy);
            let nw = is_hill(ix - 1, iy + 1);
            let ne = is_hill(ix + 1, iy + 1);

            let left_inset = if w { 0.0 } else { 15.0 };
            let right_inset = if e { 0.0 } else { 16.0 };
            let top_inset = if n { 0.0 } else { 16.0 };

            if overlaps(
                Vec2::new(tile_min_x + left_inset, tile_min_y),
                Vec2::new(tile_max_x - right_inset, tile_max_y - top_inset),
            ) {
                return true;
            }

            if !s && ty > 0 {
                let cliff_left_inset = if !w && !nw { 15.0 } else { 0.0 };
                let cliff_right_inset = if !e && !ne { 16.0 } else { 0.0 };
                if overlaps(
                    Vec2::new(tile_min_x + cliff_left_inset, tile_min_y - TILE_MAP_TILE_HEIGHT),
                    Vec2::new(tile_max_x - cliff_right_inset, tile_min_y),
                ) {
                    return true;
                }
            }

            false
        }
    }
}

/// Returns `true` if placing `player_collider` at `candidate_pos` overlaps any impassable tile
/// ([`Elevation::Water`], [`Elevation::Hill`], or cliff face) or extends outside [`WorldCoordinates`].
fn collides_with_impassable_tile(
    candidate_pos: Vec2,
    player_collider: &Collider,
    elevation_map: &ElevationMap,
    world_coords: &WorldCoordinates,
) -> bool {
    let center = candidate_pos + player_collider.offset;
    let half = player_collider.size * 0.5;
    let epsilon = 0.01;

    let min_corner = Vec2::new(center.x - half.x + epsilon, center.y - half.y + epsilon);
    let max_corner = Vec2::new(center.x + half.x - epsilon, center.y + half.y - epsilon);

    let Some((min_tx, min_ty)) =
        world_coords.world_to_tile(min_corner, TILE_MAP_TILE_WIDTH, TILE_MAP_TILE_HEIGHT)
    else {
        return true;
    };
    let Some((max_tx, max_ty)) =
        world_coords.world_to_tile(max_corner, TILE_MAP_TILE_WIDTH, TILE_MAP_TILE_HEIGHT)
    else {
        return true;
    };

    // Expand by 1 tile north so south-facing cliff faces extending below a Hill tile are checked.
    let search_max_ty = (max_ty + 1).min(elevation_map.height().saturating_sub(1));

    for ty in min_ty..=search_max_ty {
        for tx in min_tx..=max_tx {
            if tile_overlaps_collider(elevation_map, world_coords, tx, ty, min_corner, max_corner) {
                return true;
            }
        }
    }

    false
}

/// Applies movement intent to the player `Transform`, clamping to world bounds and
/// resolving X/Y axes separately against solid colliders on the same `WorldLayer`,
/// [`Elevation::Water`] tiles, and out-of-bounds positions outside [`WorldCoordinates`].
fn apply_player_movement(
    player: Single<(&mut Transform, &Collider, &WorldLayer), With<PlayerCharacter>>,
    colliders: Query<WorldColliderQuery, WorldColliderFilter>,
    world_coords: Res<WorldCoordinates>,
    elevation_map: Option<Res<ElevationMap>>,
    mut movement: ResMut<PlayerMovementFrame>,
) {
    let (mut transform, player_collider, player_layer) = player.into_inner();
    let original_pos = transform.translation;
    let mut resolved = original_pos;

    if movement.delta.x != 0.0 {
        let candidate_x = (resolved.x + movement.delta.x)
            .clamp(world_coords.get_min_x(), world_coords.get_max_x());
        let candidate_pos = Vec2::new(candidate_x, resolved.y);
        let blocked_by_tile = elevation_map.as_ref().is_some_and(|map| {
            collides_with_impassable_tile(candidate_pos, player_collider, map, &world_coords)
        });
        if !blocked_by_tile
            && !collides_with_solid(candidate_pos, player_collider, player_layer, &colliders)
        {
            resolved.x = candidate_x;
        }
    }

    if movement.delta.y != 0.0 {
        let candidate_y = (resolved.y + movement.delta.y)
            .clamp(world_coords.get_min_y(), world_coords.get_max_y());
        let candidate_pos = Vec2::new(resolved.x, candidate_y);
        let blocked_by_tile = elevation_map.as_ref().is_some_and(|map| {
            collides_with_impassable_tile(candidate_pos, player_collider, map, &world_coords)
        });
        if !blocked_by_tile
            && !collides_with_solid(candidate_pos, player_collider, player_layer, &colliders)
        {
            resolved.y = candidate_y;
        }
    }

    transform.translation = resolved;
    movement.previous_position = original_pos;
    movement.resolved_displacement =
        Vec2::new(resolved.x - original_pos.x, resolved.y - original_pos.y);
}

/// Syncs `AnimationConfig` speed, active state, and directional atlas row bounds.
fn sync_player_animation(
    player: Single<(&Direction, &mut Sprite, &mut AnimationConfig), With<PlayerCharacter>>,
    movement: Res<PlayerMovementFrame>,
) {
    let (direction, mut sprite, mut animation) = player.into_inner();

    animation.fps = if movement.is_running {
        PLAYER_CHARACTER_RUN_FPS
    } else {
        PLAYER_CHARACTER_WALK_FPS
    };
    animation.should_run_animation = movement.is_moving;

    let row_start = direction.to_row() * SPRITE_FRAMES_PER_ROW;
    let idle_index = row_start;
    let first_walk_index = row_start + 1;
    let last_walk_index = row_start + (SPRITE_FRAMES_PER_ROW - 1);

    animation.idle_sprite_index = idle_index;
    animation.first_sprite_index = first_walk_index;
    animation.last_sprite_index = last_walk_index;

    if let Some(atlas) = &mut sprite.texture_atlas {
        if !movement.is_moving {
            atlas.index = idle_index;
        } else if atlas.index < first_walk_index || atlas.index > last_walk_index {
            // Immediately step out of idle (or a previous direction's row) into frame 1
            atlas.index = first_walk_index;
        }
    }

    if !movement.is_moving {
        animation.frame_timer = AnimationConfig::timer_from_fps(animation.fps);
    }
}

/// Follows the player's actual resolved displacement while clamping to world bounds
/// and ignoring movement back toward the viewport center.
fn camera_follow_player(
    mut camera: Single<CameraQuery, CameraFilter>,
    player_transform: Single<&Transform, With<PlayerCharacter>>,
    movement: Res<PlayerMovementFrame>,
    world_coords: Res<WorldCoordinates>,
    viewport_size: Res<ViewportWorldSize>,
) {
    let mut horizontal_camera_movement = movement.resolved_displacement.x;
    let mut vertical_camera_movement = movement.resolved_displacement.y;

    let viewport_half_width = viewport_size.width / 2.0;
    let viewport_half_height = viewport_size.height / 2.0;

    let Some(viewport_center_world) = camera.0.ndc_to_world(camera.2, Vec3::ZERO) else {
        return;
    };

    let distance_before = (movement.previous_position - viewport_center_world).abs();
    let distance_after = (player_transform.translation - viewport_center_world).abs();

    if distance_before.x > distance_after.x {
        horizontal_camera_movement = 0.0;
    }

    if distance_before.y > distance_after.y {
        vertical_camera_movement = 0.0;
    }

    camera.1.translation = Vec3::new(
        (camera.1.translation.x + horizontal_camera_movement).clamp(
            world_coords.get_min_x() + viewport_half_width,
            world_coords.get_max_x() - viewport_half_width,
        ),
        (camera.1.translation.y + vertical_camera_movement).clamp(
            world_coords.get_min_y() + viewport_half_height,
            world_coords.get_max_y() - viewport_half_height,
        ),
        camera.1.translation.z,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    fn spawn_test_player(world: &mut World, pos: Vec3, direction: Direction) -> Entity {
        let row = direction.to_row();
        let first = row * SPRITE_FRAMES_PER_ROW;
        let last = first + (SPRITE_FRAMES_PER_ROW - 1);

        let sprite = Sprite {
            texture_atlas: Some(TextureAtlas {
                layout: Handle::default(),
                index: first,
            }),
            ..default()
        };

        world
            .spawn((
                PlayerCharacter,
                direction,
                Transform::from_translation(pos),
                sprite,
                AnimationConfig::new(first, last, PLAYER_CHARACTER_WALK_FPS),
                Collider {
                    offset: Vec2::ZERO,
                    size: Vec2::splat(20.0),
                    solid: true,
                },
                WorldLayer::Entity,
            ))
            .id()
    }

    // --- read_movement_intent ---

    #[test]
    fn read_movement_intent_walks_east_on_key_d() {
        let mut world = World::new();
        let mut input = ButtonInput::<KeyCode>::default();
        input.press(KeyCode::KeyD);
        world.insert_resource(input);
        world.init_resource::<PlayerMovementFrame>();

        let player = spawn_test_player(&mut world, Vec3::ZERO, Direction::South);

        world.run_system_once(read_movement_intent).unwrap();

        let frame = world.resource::<PlayerMovementFrame>();
        assert_eq!(frame.delta, Vec2::new(PLAYER_MOVEMENT_SPEED, 0.0));
        assert!(frame.is_moving);
        assert!(!frame.is_running);
        assert_eq!(*world.get::<Direction>(player).unwrap(), Direction::East);
    }

    #[test]
    fn read_movement_intent_runs_north_with_shift() {
        let mut world = World::new();
        let mut input = ButtonInput::<KeyCode>::default();
        input.press(KeyCode::ShiftLeft);
        input.press(KeyCode::KeyW);
        world.insert_resource(input);
        world.init_resource::<PlayerMovementFrame>();

        let player = spawn_test_player(&mut world, Vec3::ZERO, Direction::South);

        world.run_system_once(read_movement_intent).unwrap();

        let frame = world.resource::<PlayerMovementFrame>();
        assert_eq!(
            frame.delta,
            Vec2::new(0.0, PLAYER_MOVEMENT_SPEED * SHIFT_SPEED_MULTIPLIER)
        );
        assert!(frame.is_moving);
        assert!(frame.is_running);
        assert_eq!(*world.get::<Direction>(player).unwrap(), Direction::North);
    }

    #[test]
    fn read_movement_intent_clears_when_no_keys_pressed() {
        let mut world = World::new();
        world.insert_resource(ButtonInput::<KeyCode>::default());
        world.insert_resource(PlayerMovementFrame {
            delta: Vec2::new(5.0, 5.0),
            is_moving: true,
            is_running: true,
            previous_position: Vec3::ONE,
            resolved_displacement: Vec2::ONE,
        });

        spawn_test_player(&mut world, Vec3::ZERO, Direction::South);

        world.run_system_once(read_movement_intent).unwrap();

        let frame = world.resource::<PlayerMovementFrame>();
        assert_eq!(frame.delta, Vec2::ZERO);
        assert!(!frame.is_moving);
        assert!(!frame.is_running);
    }

    // --- apply_player_movement ---

    #[test]
    fn apply_player_movement_blocks_solid_same_layer_and_slides_on_free_axis() {
        let mut world = World::new();
        world.insert_resource(WorldCoordinates::new(20.0, 20.0, 10, 10));
        world.insert_resource(PlayerMovementFrame {
            delta: Vec2::new(5.0, 5.0),
            is_moving: true,
            ..default()
        });

        let player = spawn_test_player(&mut world, Vec3::ZERO, Direction::East);

        // Solid obstacle directly to the right (x = 22, half-width 10 => min_x = 12;
        // player at x = 5 with half-width 10 => max_x = 15 -> overlaps on X, clear on Y).
        world.spawn((
            Transform::from_translation(Vec3::new(22.0, 0.0, 0.0)),
            Collider {
                offset: Vec2::ZERO,
                size: Vec2::splat(20.0),
                solid: true,
            },
            WorldLayer::Entity,
        ));

        world.run_system_once(apply_player_movement).unwrap();

        let pos = world.get::<Transform>(player).unwrap().translation;
        assert_eq!(pos, Vec3::new(0.0, 5.0, 0.0));

        let frame = world.resource::<PlayerMovementFrame>();
        assert_eq!(frame.previous_position, Vec3::ZERO);
        assert_eq!(frame.resolved_displacement, Vec2::new(0.0, 5.0));
    }

    #[test]
    fn apply_player_movement_ignores_non_solid_and_other_layer_colliders() {
        let mut world = World::new();
        world.insert_resource(WorldCoordinates::new(20.0, 20.0, 10, 10));
        world.insert_resource(PlayerMovementFrame {
            delta: Vec2::new(5.0, 0.0),
            is_moving: true,
            ..default()
        });

        let player = spawn_test_player(&mut world, Vec3::ZERO, Direction::East);

        // Non-solid trigger on same layer
        world.spawn((
            Transform::from_translation(Vec3::new(10.0, 0.0, 0.0)),
            Collider {
                offset: Vec2::ZERO,
                size: Vec2::splat(20.0),
                solid: false,
            },
            WorldLayer::Entity,
        ));

        // Solid collider on a different layer
        world.spawn((
            Transform::from_translation(Vec3::new(10.0, 0.0, 0.0)),
            Collider {
                offset: Vec2::ZERO,
                size: Vec2::splat(20.0),
                solid: true,
            },
            WorldLayer::Ground,
        ));

        world.run_system_once(apply_player_movement).unwrap();

        let pos = world.get::<Transform>(player).unwrap().translation;
        assert_eq!(pos, Vec3::new(5.0, 0.0, 0.0));
    }

    #[test]
    fn apply_player_movement_clamps_to_world_bounds() {
        let mut world = World::new();
        world.insert_resource(WorldCoordinates::new(20.0, 20.0, 1, 1));
        world.insert_resource(PlayerMovementFrame {
            delta: Vec2::new(25.0, -25.0),
            is_moving: true,
            ..default()
        });

        let player = spawn_test_player(&mut world, Vec3::ZERO, Direction::East);

        world.run_system_once(apply_player_movement).unwrap();

        let pos = world.get::<Transform>(player).unwrap().translation;
        assert_eq!(pos, Vec3::new(10.0, -10.0, 0.0));
    }

    // --- sync_player_animation ---

    #[test]
    fn sync_player_animation_updates_fps_row_bounds_and_resets_out_of_range_atlas_index() {
        let mut world = World::new();
        world.insert_resource(PlayerMovementFrame {
            is_moving: true,
            is_running: true,
            ..default()
        });

        // Start facing East, but with an atlas index belonging to another row
        let player = spawn_test_player(&mut world, Vec3::ZERO, Direction::East);
        let stale_index = Direction::South.to_row() * SPRITE_FRAMES_PER_ROW + 3;
        world
            .get_mut::<Sprite>(player)
            .unwrap()
            .texture_atlas
            .as_mut()
            .unwrap()
            .index = stale_index;

        world.run_system_once(sync_player_animation).unwrap();

        let anim = world.get::<AnimationConfig>(player).unwrap();

        assert_eq!(anim.fps, PLAYER_CHARACTER_RUN_FPS);
        assert!(anim.should_run_animation);

        let row_start = Direction::East.to_row() * SPRITE_FRAMES_PER_ROW;
        let expected_idle = row_start;
        let expected_first = row_start + 1;
        let expected_last = row_start + (SPRITE_FRAMES_PER_ROW - 1);

        assert_eq!(anim.idle_sprite_index, expected_idle);
        assert_eq!(anim.first_sprite_index, expected_first);
        assert_eq!(anim.last_sprite_index, expected_last);

        let atlas_index = world
            .get::<Sprite>(player)
            .unwrap()
            .texture_atlas
            .as_ref()
            .unwrap()
            .index;
        assert_eq!(atlas_index, expected_first);
    }

    #[test]
    fn sync_player_animation_snaps_to_idle_frame_when_stopped() {
        let mut world = World::new();
        world.insert_resource(PlayerMovementFrame {
            is_moving: false,
            is_running: false,
            ..default()
        });

        let player = spawn_test_player(&mut world, Vec3::ZERO, Direction::West);
        let expected_idle = Direction::West.to_row() * SPRITE_FRAMES_PER_ROW;
        world
            .get_mut::<Sprite>(player)
            .unwrap()
            .texture_atlas
            .as_mut()
            .unwrap()
            .index = expected_idle + 4;

        world.run_system_once(sync_player_animation).unwrap();

        let anim = world.get::<AnimationConfig>(player).unwrap();
        assert_eq!(anim.fps, PLAYER_CHARACTER_WALK_FPS);
        assert!(!anim.should_run_animation);

        let atlas_index = world
            .get::<Sprite>(player)
            .unwrap()
            .texture_atlas
            .as_ref()
            .unwrap()
            .index;
        assert_eq!(atlas_index, expected_idle);
    }

    #[test]
    fn apply_player_movement_blocks_water_tiles_and_slides_along_shoreline() {
        use crate::resources::elevation::HeightMap;

        let mut world = World::new();
        let coords = WorldCoordinates::new(TILE_MAP_TILE_WIDTH, TILE_MAP_TILE_HEIGHT, 4, 4);
        let start_pos = coords.tile_to_world_center(1, 1, TILE_MAP_TILE_WIDTH, TILE_MAP_TILE_HEIGHT);
        world.insert_resource(coords);

        // 4x4 Flat grid with Water at tile (2, 1) directly east of the player.
        let hm = HeightMap::from_raw(4, 4, vec![0.5; 16]);
        let mut elev = ElevationMap::from_height_map_with_densities(&hm, 0.0, 0.0, 0);
        elev.set(2, 1, Elevation::Water);
        world.insert_resource(elev);

        world.insert_resource(PlayerMovementFrame {
            delta: Vec2::new(20.0, 6.0),
            is_moving: true,
            is_running: false,
            ..default()
        });

        let player = spawn_test_player(&mut world, start_pos.extend(0.0), Direction::East);
        // Zero collider offset so player center matches collider center.
        world.get_mut::<Collider>(player).unwrap().offset = Vec2::ZERO;

        world.run_system_once(apply_player_movement).unwrap();

        let pos = world.get::<Transform>(player).unwrap().translation;
        assert_eq!(pos.x, start_pos.x, "East movement into Water tile should be blocked");
        assert_eq!(
            pos.y,
            start_pos.y + 6.0,
            "North movement along Flat shoreline should still slide"
        );
    }

    #[test]
    fn apply_player_movement_blocks_hills_and_cliff_faces() {
        use crate::resources::elevation::HeightMap;

        let mut world = World::new();
        let coords = WorldCoordinates::new(TILE_MAP_TILE_WIDTH, TILE_MAP_TILE_HEIGHT, 5, 5);
        // Start at (2, 1), two tiles south of Hill at (2, 3); tile (2, 2) is the cliff face.
        let start_pos = coords.tile_to_world_center(2, 1, TILE_MAP_TILE_WIDTH, TILE_MAP_TILE_HEIGHT);
        world.insert_resource(coords);

        let hm = HeightMap::from_raw(5, 5, vec![0.5; 25]);
        let mut elev = ElevationMap::from_height_map_with_densities(&hm, 0.0, 0.0, 0);
        elev.set(2, 3, Elevation::Hill);
        world.insert_resource(elev);

        world.insert_resource(PlayerMovementFrame {
            delta: Vec2::new(4.0, 24.0),
            is_moving: true,
            is_running: false,
            ..default()
        });

        let player = spawn_test_player(&mut world, start_pos.extend(0.0), Direction::North);
        world.get_mut::<Collider>(player).unwrap().offset = Vec2::ZERO;

        world.run_system_once(apply_player_movement).unwrap();

        let pos = world.get::<Transform>(player).unwrap().translation;
        assert_eq!(
            pos.x,
            start_pos.x + 4.0,
            "East movement along Flat ground should still slide"
        );
        assert_eq!(
            pos.y, start_pos.y,
            "North movement into the cliff face tile below Elevation::Hill should be blocked"
        );
    }

    #[test]
    fn apply_player_movement_allows_walking_up_to_inset_west_hill_rim() {
        use crate::resources::elevation::HeightMap;

        let mut world = World::new();
        let coords = WorldCoordinates::new(TILE_MAP_TILE_WIDTH, TILE_MAP_TILE_HEIGHT, 4, 4);
        // Player at (1, 1), Hill at (2, 1) whose visible left rim is inset +15px inside tile (2, 1).
        let start_pos = coords.tile_to_world_center(1, 1, TILE_MAP_TILE_WIDTH, TILE_MAP_TILE_HEIGHT);
        world.insert_resource(coords);

        let hm = HeightMap::from_raw(4, 4, vec![0.5; 16]);
        let mut elev = ElevationMap::from_height_map_with_densities(&hm, 0.0, 0.0, 0);
        elev.set(2, 1, Elevation::Hill);
        elev.set(2, 2, Elevation::Hill);
        world.insert_resource(elev);

        // Move east by 10px: player right edge enters the flat left 15px margin of tile (2, 1)
        // and should NOT be blocked yet.
        world.insert_resource(PlayerMovementFrame {
            delta: Vec2::new(10.0, 0.0),
            is_moving: true,
            is_running: false,
            ..default()
        });

        let player = spawn_test_player(&mut world, start_pos.extend(0.0), Direction::East);
        world.get_mut::<Collider>(player).unwrap().offset = Vec2::ZERO;

        world.run_system_once(apply_player_movement).unwrap();

        let pos = world.get::<Transform>(player).unwrap().translation;
        assert_eq!(
            pos.x,
            start_pos.x + 10.0,
            "Player should be able to walk up to the +15px inset west cliff rim"
        );
    }
}
