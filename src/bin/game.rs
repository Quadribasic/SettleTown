use std::time::Duration;

use bevy::{
    prelude::*,
    tasks::{block_on, futures_lite::future, AsyncComputeTaskPool, Task},
    window::WindowPlugin,
};
use clap::Parser;
use settle_town::entities::EntityAssetPlugin;
use settle_town::systems::aabb_rendering::{draw_collider_aabbs, toggle_aabb_rendering};
use settle_town::{
    event_handling::events::{listen_for_file_open_requested, FileOpenRequestedEvent},
    plugins::{
        game_world_window::{
            SettleTownGameWorldWindowPlugin, DEFAULT_WINDOW_HEIGHT, DEFAULT_WINDOW_WIDTH,
        },
        layer::{
            ComputeLayerTask, EdgeDirection, GeneratedWorld, GroundLayerBuilder, GroundTileType,
            LayerStack, TILE_MAP_TILE_HEIGHT, TILE_MAP_TILE_WIDTH,
        },
        splash_screen::SettleTownLoadingSplashScreenPlugin,
    },
    resources::{
        biomes::BiomeMap,
        config::{KeyMapping, SettleTownConfig, SettleTownKeyboardMapping},
        elevation::{ElevationMap, HeightMap},
        props::WorldPropPlacements,
        rivers::carve_rivers,
        world::{PlayerSpawn, WorldCoordinates},
        world_gen::WorldGenParams,
    },
    states::game_states::{GameState, LoadingState},
    systems::keyboard_input::handle_key,
};

/// Command-line arguments for the SettleTown game binary.
#[derive(Parser, Debug)]
#[command(
    author,
    version,
    about = env!("CARGO_PKG_NAME"),
    long_about = env!("CARGO_PKG_DESCRIPTION")
)]
struct Args {
    /// Add the base configuration file (if it hasn't been added already)
    /// and exit.
    #[arg(long)]
    create_config_file: bool,

    /// Add the base configuration file, overwriting it if it exists.
    #[arg(long)]
    overwrite_config_file_with_default: bool,

    /// World generation seed (uses the built-in default seed when omitted).
    #[arg(long)]
    seed: Option<u64>,
}

#[derive(Component)]
pub struct DefaultWindow;

/// The minimum duration that the splash screen should be visible. If the loading of
/// the game takes longer than this, then the splash screen will be displayed for as
/// long as it takes to load. Otherwise, the splash screen will be displayed for the
/// length of time specified here.
struct DurationSplashScreenVisible(Duration);

impl Default for DurationSplashScreenVisible {
    fn default() -> Self {
        DurationSplashScreenVisible(Duration::from_secs(5))
    }
}

#[derive(Debug, Event)]
pub struct GameWorldCreatedEvent;

fn main() {
    let args = Args::parse();

    // Create the app and and default plugins before all else because this sets
    // up logging and other things that are necessary for the rest of the application.
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            visible: false,
            ..default()
        }),
        ..default()
    }));

    let configuration = if args.overwrite_config_file_with_default {
        SettleTownConfig::clobber_from_default()
    } else {
        SettleTownConfig::create_from_default()
    };

    // Insert the configuration resource into the app
    app.insert_resource(configuration);
    let mut world_gen_params = WorldGenParams::default();
    if let Some(seed) = args.seed {
        world_gen_params.seed = seed;
    }
    app.insert_resource(world_gen_params);

    // This just controls whether we want to exit after clobbering or initializing the configuration
    // file.
    if !args.create_config_file && !args.overwrite_config_file_with_default {
        // Add the marker component to the default window.
        app.add_systems(Startup, label_default_window);

        app.add_plugins(SettleTownLoadingSplashScreenPlugin);
        app.add_systems(
            Update,
            transition_from_loading_splash_screen_once_time_has_elapsed.run_if(
                in_state(GameState::LoadingSplashScreen)
                    .and(in_state(LoadingState::ReticulatingSplines)),
            ),
        );
        app.add_systems(
            OnExit(GameState::LoadingSplashScreen),
            make_default_window_invisible,
        );

        app.add_systems(
            OnEnter(LoadingState::IntializingLoadingSplashScreen),
            create_game_world,
        );
        app.add_systems(
            Update,
            poll_layer_stack_task.run_if(in_state(LoadingState::CreatingGameWorld)),
        );

        app.add_systems(
            Update,
            (toggle_aabb_rendering, draw_collider_aabbs).run_if(in_state(GameState::InGameWorld)),
        );

        app.add_plugins(SettleTownGameWorldWindowPlugin {
            enabled_state: GameState::InGameWorld,
            _is_fullscreen: false,
            window_width: DEFAULT_WINDOW_WIDTH as i32,
            window_height: DEFAULT_WINDOW_HEIGHT as i32,
        });
        app.add_plugins(EntityAssetPlugin);

        let mut keyboard_mapping = SettleTownKeyboardMapping::new();
        keyboard_mapping.add_mapping(KeyMapping {
            key: KeyCode::KeyO,
            first_modifiers: Some(vec![KeyCode::SuperLeft, KeyCode::SuperRight]),
            second_modifiers: None,
            event_trigger: Box::new(FileOpenRequestedEvent),
        });

        app.insert_resource(keyboard_mapping);
        app.add_event::<FileOpenRequestedEvent>();
        app.add_systems(Update, (handle_key, listen_for_file_open_requested));

        app.run();
    }
}

fn transition_from_loading_splash_screen_once_time_has_elapsed(
    length: Local<DurationSplashScreenVisible>,
    time: Res<Time<Fixed>>,
    state: Res<State<GameState>>,
    mut next_state: ResMut<NextState<GameState>>,
) {
    if time.elapsed_secs() >= length.0.as_secs() as f32
        && *state.get() == GameState::LoadingSplashScreen
    {
        info!(
            "{:?} seconds have elapsed. Transitioning states...",
            length.0.as_secs()
        );
        next_state.set(GameState::InGameWorld);
    }
}

fn label_default_window(mut commands: Commands, window: Query<Entity, Added<Window>>) {
    if let Ok(window_entity) = window.single() {
        commands.entity(window_entity).insert(DefaultWindow);
    }
}

fn make_default_window_invisible(
    mut commands: Commands,
    default_window: Query<Entity, With<DefaultWindow>>,
) {
    // Then despawn the default window
    info!("Despawning default window");
    if let Ok(default_window_entity) = default_window.single() {
        commands.entity(default_window_entity).despawn();
    } else {
        info!("No default window was detected, skipping despawn")
    }
}

fn create_game_world(
    mut commands: Commands,
    params: Res<WorldGenParams>,
    mut next_state: ResMut<NextState<LoadingState>>,
) {
    // Note that this needs to happen in a separate thread because it takes a long time and
    // we don't want to block the main thread.
    let thread_pool = AsyncComputeTaskPool::get();
    let params = params.clone();

    // Spawn new task on the AsyncComputeTaskPool; the task will be
    // executed in the background, and the Task future returned by
    // spawn() can be used to poll for the result
    let task: Task<GeneratedWorld> = thread_pool.spawn(async move {
        info!("Starting world creation with {:?}", params);

        let (layer_width, layer_height) = params.dimensions();
        let height_map = HeightMap::generate(&params);
        let mut elevation_map = ElevationMap::from_height_map(&height_map, &params);
        let _river_result = carve_rivers(&height_map, &mut elevation_map, &params);
        let biome_map = BiomeMap::generate(&height_map, &params);

        let world_coords = WorldCoordinates::new(
            TILE_MAP_TILE_WIDTH,
            TILE_MAP_TILE_HEIGHT,
            layer_width,
            layer_height,
        );
        let player_spawn = PlayerSpawn::from_elevation_map(
            &elevation_map,
            &world_coords,
            TILE_MAP_TILE_WIDTH,
            TILE_MAP_TILE_HEIGHT,
        );
        let mut rng = params.create_rng();

        let mut layer_stack = LayerStack::new();
        layer_stack.add_layers(
            GroundLayerBuilder::new(layer_width, layer_height, GroundTileType::Grass)
                .add_edges_and_corner_tiles_for_base_tile(
                    GroundTileType::Grass,
                    vec![
                        (
                            EdgeDirection::OutsideTopLeft,
                            GroundTileType::GrassEdgeOutsideTopLeft,
                        ),
                        (EdgeDirection::Top, GroundTileType::GrassEdgeTop),
                        (
                            EdgeDirection::OutsideTopRight,
                            GroundTileType::GrassEdgeOutsideTopRight,
                        ),
                        (EdgeDirection::Right, GroundTileType::GrassEdgeRight),
                        (
                            EdgeDirection::OutsideBottomRight,
                            GroundTileType::GrassEdgeOutsideBottomRight,
                        ),
                        (EdgeDirection::Bottom, GroundTileType::GrassEdgeBottom),
                        (
                            EdgeDirection::OutsideBottomLeft,
                            GroundTileType::GrassEdgeOutsideBottomLeft,
                        ),
                        (EdgeDirection::Left, GroundTileType::GrassEdgeLeft),
                    ],
                )
                .apply_biomes_and_elevation(&elevation_map, &biome_map, &mut rng)
                .build(),
        );

        let prop_placements = WorldPropPlacements::generate(
            &elevation_map,
            &biome_map,
            &world_coords,
            &player_spawn,
            &params,
            TILE_MAP_TILE_WIDTH,
            TILE_MAP_TILE_HEIGHT,
        );
        info!(
            "World creation complete ({} static props placed)",
            prop_placements.len()
        );
        GeneratedWorld {
            layer_stack,
            height_map,
            elevation_map,
            biome_map,
            player_spawn,
            prop_placements,
        }
    });

    commands.insert_resource(ComputeLayerTask { task });
    next_state.set(LoadingState::CreatingGameWorld);
}

// Add a system to poll for the task completion and insert the resource
fn poll_layer_stack_task(
    mut commands: Commands,
    mut compute_layer_task: ResMut<ComputeLayerTask>,
    mut next_state: ResMut<NextState<LoadingState>>,
) {
    if let Some(generated) = block_on(future::poll_once(&mut compute_layer_task.task)) {
        commands.insert_resource(generated.layer_stack);
        commands.insert_resource(generated.height_map);
        commands.insert_resource(generated.elevation_map);
        commands.insert_resource(generated.biome_map);
        commands.insert_resource(generated.player_spawn);
        commands.insert_resource(generated.prop_placements);
        next_state.set(LoadingState::ReticulatingSplines);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_parses_optional_seed() {
        let default_args = Args::try_parse_from(["game"]).unwrap();
        assert_eq!(default_args.seed, None);

        let seeded_args = Args::try_parse_from(["game", "--seed", "9"]).unwrap();
        assert_eq!(seeded_args.seed, Some(9));
    }
}
