use std::collections::HashMap;

use bevy::{
    app::{Plugin, Update},
    asset::{AssetServer, Assets, Handle},
    ecs::{component::Component, entity::Entity, system::Query},
    input::ButtonInput,
    log::info,
    math::Vec2,
    prelude::{in_state, Commands, IntoScheduleConfigs, KeyCode, Res, Resource, Single, With},
    tasks::Task,
    transform::components::Transform,
};
use bevy_ecs_tilemap::{
    map::{TilemapId, TilemapSize, TilemapTexture, TilemapTileSize, TilemapType},
    prelude::*,
    tiles::{TileBundle, TilePos, TileStorage, TileTextureIndex},
    TilemapBundle, TilemapPlugin,
};
use bevy_state::state::{OnEnter, States};
use mapgen::{DrunkardsWalk, MapBuilder as MapgenMapBuilder, TileType};
use rand::{rngs::StdRng, Rng};
use serde::{Deserialize, Serialize};

use crate::{
    entities::{schema::EntityDefinition, spawn_entity_from_definition, YSortOffset},
    plugins::player_character::PlayerCharacter,
    resources::{
        biomes::{Biome, BiomeMap},
        elevation::{Elevation, ElevationMap, HeightMap},
        world::{PlayerSpawn, WorldCoordinates},
        world_gen::WorldGenParams,
    },
};

pub const TILE_MAP_TILE_WIDTH: f32 = 32.0;
pub const TILE_MAP_TILE_HEIGHT: f32 = 32.0;

/// Self-contained world layers ordered from bottom to top.
/// Entities only collide with and Y-sort against other entities on the same layer.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorldLayer {
    Ground,
    GroundDecoration1,
    Foundation,
    GroundDecoration2,
    #[default]
    Entity,
    #[allow(dead_code)]
    Floating,
}

impl WorldLayer {
    pub const fn base_z(self) -> f32 {
        match self {
            Self::Ground => 0.0,
            Self::GroundDecoration1 => 100.0,
            Self::Foundation => 200.0,
            Self::GroundDecoration2 => 300.0,
            Self::Entity => 400.0,
            Self::Floating => 500.0,
        }
    }

    /// Computes a Y-sorted Z coordinate strictly inside this layer's 100-unit band.
    pub fn y_sorted_z(self, y: f32, y_sort_offset: f32) -> f32 {
        const BAND_MIDPOINT: f32 = 50.0;
        const Y_SORT_SCALE: f32 = 0.001;
        let ground_y = y + y_sort_offset;
        self.base_z() + (BAND_MIDPOINT - ground_y * Y_SORT_SCALE).clamp(0.0, 99.9)
    }
}

#[derive(Component)]
struct PendingEntity {
    handle: Handle<EntityDefinition>,
    position: Vec2,
    layer: WorldLayer,
}

fn spawn_starter_entities(mut commands: Commands, asset_server: Res<AssetServer>) {
    let starter_placements: &[(&str, Vec2, WorldLayer)] = &[
        // Trees (test tall canopy Y-sorting + trunk blocking)
        (
            "sprites/static/world/deciduous-tree-1.entity.json",
            Vec2::new(160.0, 64.0),
            WorldLayer::Entity,
        ),
        (
            "sprites/static/world/deciduous-tree-1.entity.json",
            Vec2::new(-180.0, 120.0),
            WorldLayer::Entity,
        ),
        (
            "sprites/static/world/pine-tree-1.entity.json",
            Vec2::new(-140.0, -96.0),
            WorldLayer::Entity,
        ),
        // Boulder (test wide low obstacle + diagonal wall-sliding)
        (
            "sprites/static/world/boulder-1.entity.json",
            Vec2::new(112.0, -96.0),
            WorldLayer::Entity,
        ),
        // Row of fence posts (test tight repeated colliders + Y-sorting)
        (
            "sprites/static/world/fence-post-1.entity.json",
            Vec2::new(-48.0, 144.0),
            WorldLayer::Entity,
        ),
        (
            "sprites/static/world/fence-post-1.entity.json",
            Vec2::new(0.0, 144.0),
            WorldLayer::Entity,
        ),
        (
            "sprites/static/world/fence-post-1.entity.json",
            Vec2::new(48.0, 144.0),
            WorldLayer::Entity,
        ),
        // Non-blocking ground decorations (collider: null, lower layer)
        (
            "sprites/static/world/wildflower-patch-1.entity.json",
            Vec2::new(64.0, -24.0),
            WorldLayer::GroundDecoration2,
        ),
        (
            "sprites/static/world/wildflower-patch-1.entity.json",
            Vec2::new(-72.0, 40.0),
            WorldLayer::GroundDecoration2,
        ),
    ];

    for &(path, position, layer) in starter_placements {
        let handle: Handle<EntityDefinition> = asset_server.load(path);
        commands.spawn(PendingEntity {
            handle,
            position,
            layer,
        });
    }
}

fn hydrate_spawned_entities(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    definitions: Res<Assets<EntityDefinition>>,
    query: Query<(Entity, &PendingEntity)>,
) {
    for (pending_entity, pending) in &query {
        let Some(def) = definitions.get(&pending.handle) else {
            continue;
        };

        let spawned =
            spawn_entity_from_definition(&mut commands, &asset_server, def, pending.position);

        let initial_z = pending
            .layer
            .y_sorted_z(pending.position.y, def.sprite.y_sort_offset);

        commands.entity(spawned).insert((
            pending.layer,
            Transform::from_translation(pending.position.extend(initial_z)),
        ));

        commands.entity(pending_entity).despawn();
    }
}

fn y_sort_entities(mut query: Query<(&mut Transform, &YSortOffset, &WorldLayer)>) {
    for (mut transform, y_sort_offset, layer) in &mut query {
        transform.translation.z = layer.y_sorted_z(transform.translation.y, y_sort_offset.0);
    }
}

/// Logs a 7x7 tile grid around the player when `F3` is pressed, showing `Elevation` and
/// `water_layer` texture indices for debugging shoreline transitions.
fn debug_dump_tiles_around_player(
    keys: Res<ButtonInput<KeyCode>>,
    player: Single<&Transform, With<PlayerCharacter>>,
    world_coords: Res<WorldCoordinates>,
    elevation_map: Option<Res<ElevationMap>>,
    layer_stack: Option<Res<LayerStack>>,
    params: Res<WorldGenParams>,
) {
    if !keys.just_pressed(KeyCode::F3) {
        return;
    }

    let pos = player.translation.truncate();
    let Some((tx, ty)) = world_coords.world_to_tile(pos, TILE_MAP_TILE_WIDTH, TILE_MAP_TILE_HEIGHT)
    else {
        info!("F3 debug: player at {pos:?} is outside WorldCoordinates");
        return;
    };

    let water_layer = layer_stack
        .as_ref()
        .and_then(|stack| {
            (0..stack.get_num_layers())
                .filter_map(|i| stack.get_layer_at_level(i))
                .find(|layer| layer.texture_path() == "tiles/watergrass.png")
        });

    let mut lines = Vec::new();
    for dy in (-3_isize..=3).rev() {
        let mut row = String::new();
        for dx in -3_isize..=3 {
            let cell = match (tx.checked_add_signed(dx), ty.checked_add_signed(dy)) {
                (Some(nx), Some(ny)) => {
                    let elev_ch = match elevation_map.as_ref().and_then(|m| m.get(nx, ny)) {
                        Some(Elevation::Water) => 'W',
                        Some(Elevation::Flat) => 'F',
                        Some(Elevation::Hill) => 'H',
                        None => '?',
                    };
                    let w_idx = water_layer
                        .and_then(|l| l.get_tile_index_at(nx, ny))
                        .map_or_else(|| "--".to_string(), |idx| format!("{idx:02}"));
                    format!("{elev_ch}({w_idx})")
                }
                _ => "  OOB ".to_string(),
            };
            row.push_str(&format!("{cell} "));
        }
        lines.push(format!("y={:+} | {row}", dy));
    }

    info!(
        "F3 tile dump (seed={:#x}, player_tile=({tx}, {ty})):\n{}",
        params.seed,
        lines.join("\n")
    );
}

pub struct SettleTownLayerPlugin<S: States> {
    enabled_state: S,
}

impl<S: States> SettleTownLayerPlugin<S> {
    pub fn new(enabled_state: S) -> Self {
        Self { enabled_state }
    }
}

impl<S: States> Plugin for SettleTownLayerPlugin<S> {
    fn build(&self, app: &mut bevy::prelude::App) {
        app.init_resource::<WorldGenParams>();
        let (default_width, default_height) = WorldGenParams::default().dimensions();
        app.insert_resource(WorldCoordinates::new(
            TILE_MAP_TILE_WIDTH,
            TILE_MAP_TILE_HEIGHT,
            default_width,
            default_height,
        ));
        app.add_systems(
            OnEnter(self.enabled_state.clone()),
            (
                sync_world_coordinates,
                setup_rendering_of_layers,
                spawn_starter_entities,
            ),
        );
        app.add_systems(
            Update,
            (
                hydrate_spawned_entities,
                y_sort_entities,
                debug_dump_tiles_around_player.run_if(in_state(self.enabled_state.clone())),
            ),
        );
        app.add_plugins(TilemapPlugin);
    }
}

fn sync_world_coordinates(mut commands: Commands, params: Res<WorldGenParams>) {
    let (width, height) = params.dimensions();
    commands.insert_resource(WorldCoordinates::new(
        TILE_MAP_TILE_WIDTH,
        TILE_MAP_TILE_HEIGHT,
        width,
        height,
    ));
}

fn setup_rendering_of_layers(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    layer_stack: Res<LayerStack>,
) {
    // info!("There are {} layers!", layer_stack.get_num_layers());
    for layer_num in 0..layer_stack.get_num_layers() {
        let layer = layer_stack.get_layer_at_level(layer_num).unwrap();
        let map_size = layer.get_size();
        let width = map_size.0 as u32;
        let height = map_size.1 as u32;
        let tilemap_size = TilemapSize {
            x: width,
            y: height,
        };

        let texture_path = layer.texture_path().to_string();
        let tilemap_texture = asset_server.load(texture_path);

        let mut tile_storage = TileStorage::empty(tilemap_size);
        let tilemap_entity = commands.spawn_empty().id();

        for x in 0..width {
            for y in 0..height {
                if let Some(tile_index) = layer.get_tile_index_at(x as usize, y as usize) {
                    let tile_pos = TilePos { x, y };
                    let tile_entity = commands
                        .spawn((TileBundle {
                            position: tile_pos,
                            texture_index: TileTextureIndex(tile_index),
                            tilemap_id: TilemapId(tilemap_entity),
                            ..Default::default()
                        },))
                        .id();
                    tile_storage.set(&tile_pos, tile_entity);
                }
            }
        }

        let tile_size = TilemapTileSize {
            x: TILE_MAP_TILE_WIDTH,
            y: TILE_MAP_TILE_HEIGHT,
        };
        let grid_size = tile_size.into();
        let map_type = TilemapType::default();

        let tilemap_layer = match layer_num {
            0 => WorldLayer::Ground,
            1 => WorldLayer::GroundDecoration1,
            2 => WorldLayer::Foundation,
            3 => WorldLayer::GroundDecoration2,
            _ => WorldLayer::GroundDecoration2,
        };

        let z = layer.z_override().unwrap_or_else(|| tilemap_layer.base_z());

        commands.entity(tilemap_entity).insert((
            tilemap_layer,
            TilemapBundle {
                grid_size,
                map_type,
                size: tilemap_size,
                storage: tile_storage,
                texture: TilemapTexture::Single(tilemap_texture),
                tile_size,
                anchor: TilemapAnchor::Center,
                transform: Transform::from_xyz(0.0, 0.0, z),
                ..Default::default()
            },
        ));
    }
}

/// Output of the background world generation task, containing the rendered layer stack,
/// continuous heightmap, discrete elevation grid, biome assignments, and safe player spawn.
pub struct GeneratedWorld {
    pub layer_stack: LayerStack,
    pub height_map: HeightMap,
    pub elevation_map: ElevationMap,
    pub biome_map: BiomeMap,
    pub player_spawn: PlayerSpawn,
}

/// A resource that contains a task that will compute the necessary layers and elevation
/// data within the world.
#[derive(Resource)]
pub struct ComputeLayerTask {
    pub task: Task<GeneratedWorld>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub enum EdgeDirection {
    Top,
    OutsideTopRight,
    Right,
    OutsideBottomRight,
    Bottom,
    OutsideBottomLeft,
    Left,
    OutsideTopLeft,
}

#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub enum GroundTileType {
    GrassEdgeInsideCornerTopLeft = 1,
    RockyDirtEdgeInsideTopLeft = 4,
    RockyDirtEdgeInsideTopRight = 5,
    RockyDirtEdgeInsideBottomLeft = 10,
    RockyDirtEdgeInsideBottomRight = 11,
    GrassEdgeOutsideTopLeft = 12,
    GrassEdgeTop = 13,
    GrassEdgeOutsideTopRight = 14,
    RockyDirtEdgeOutsideTopLeft = 15,
    RockyDirtEdgeTop = 16,
    RockyDirtEdgeOutsideTopRight = 17,
    GrassEdgeLeft = 18,
    Grass = 19,
    GrassEdgeRight = 20,
    RockyDirtEdgeLeft = 21,
    RockyDirt = 22,
    RockyDirtEdgeRight = 23,
    GrassEdgeOutsideBottomLeft = 24,
    GrassEdgeBottom = 25,
    GrassEdgeOutsideBottomRight = 26,
    RockyDirtEdgeOutsideBottomLeft = 27,
    RockyDirtEdgeBottom = 28,
    RockyDirtEdgeOutsideBottomRight = 29,
    GrassAlternate1 = 30,
    GrassAlternate2 = 31,
    GrassAlternate3 = 32,
    RockyDirtAlternate1 = 33,
    RockyDirtAlternate2 = 34,
    RockyDirtAlternate3 = 35,
}

impl From<GroundTileType> for u32 {
    fn from(val: GroundTileType) -> Self {
        val as u32
    }
}

impl GroundTileType {
    /// Converts this `6×6` combined-sheet index into the matching `3×6` index for
    /// `tiles/prairie.png` (left half) or `tiles/badlands.png` (right half).
    pub fn to_single_sheet_index(&self) -> u32 {
        let idx = self.clone() as u32;
        let row = idx / 6;
        let col = (idx % 6) % 3;
        row * 3 + col
    }
}

/// Tile indices in the 3x6 `tiles/watergrass.png` shoreline tilesheet.
#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WaterShoreTile {
    IslandTopLeft = 1,
    IslandTopRight = 2,
    IslandBottomLeft = 4,
    IslandBottomRight = 5,
    OuterTopLeft = 6,
    EdgeTop = 7,
    OuterTopRight = 8,
    EdgeLeft = 9,
    Center = 10,
    EdgeRight = 11,
    OuterBottomLeft = 12,
    EdgeBottom = 13,
    OuterBottomRight = 14,
    Ripple1 = 15,
    Ripple2 = 16,
    Ripple3 = 17,
}

impl From<WaterShoreTile> for u32 {
    fn from(val: WaterShoreTile) -> Self {
        val as u32
    }
}

/// Tile indices in the 12x10 elevated terrain tilesheets (`tiles/elevated-prairie.png`,
/// `tiles/elevated-woodland.png`, and `tiles/elevated-badlands.png`).
#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ElevatedTile {
    TopLeft = 5,
    Top = 6,
    TopRight = 7,
    Left = 17,
    Center = 18,
    Right = 19,
    InnerBottomLeft = 20,
    InnerBottomRight = 21,
    BottomLeft = 29,
    Bottom = 30,
    BottomRight = 31,
    LeftWithCliff = 32,
    RightWithCliff = 33,
    CliffLeft = 41,
    CliffCenter = 42,
    CliffRight = 43,
    LeftWithCliffBase = 44,
    RightWithCliffBase = 45,
    CliffBaseLeft = 53,
    CliffBaseCenter = 54,
    CliffBaseRight = 55,
    CliffStepDiagRight = 56,
    CliffStepDiagLeft = 84,
    InnerTopLeft = 108,
    InnerTopRight = 109,
    BottomRightWithCliffBase = 110,
    BottomLeftWithCliffBase = 111,
    BottomStepLeft = 112,
    CliffStepUpperLeft = 113,
    CliffStepLowerRight = 114,
    CliffBaseStepRight = 115,
    BottomStepRight = 116,
    CliffStepUpperRight = 117,
    CliffStepLowerLeft = 118,
    CliffBaseStepLeft = 119,
}

impl From<ElevatedTile> for u32 {
    fn from(val: ElevatedTile) -> Self {
        val as u32
    }
}

/// A layer that can be rendered to the screen.
#[derive(Clone)]
pub struct Layer {
    /// The size of the layer, (width, height), in tiles.
    layer_size: (usize, usize),
    tiles: Vec<Vec<Option<GroundTileType>>>,
    raw_indices: Option<Vec<Vec<Option<u32>>>>,
    default_tile: Option<GroundTileType>,
    texture_path: String,
    z_override: Option<f32>,
}

impl Layer {
    /// Initialize an empty `Layer` with a specified width and height using `tiles/prairie.png`.
    pub fn new(width: usize, height: usize) -> Self {
        let tiles: Vec<Vec<Option<GroundTileType>>> = vec![vec![None; height]; width];

        Self {
            layer_size: (width, height),
            tiles,
            raw_indices: None,
            default_tile: None,
            texture_path: String::from("tiles/prairie.png"),
            z_override: None,
        }
    }

    /// Initialize an empty `Layer` backed by raw tile texture indices from `texture_path`.
    pub fn new_raw(width: usize, height: usize, texture_path: impl Into<String>) -> Self {
        Self {
            layer_size: (width, height),
            tiles: vec![vec![None; height]; width],
            raw_indices: Some(vec![vec![None; height]; width]),
            default_tile: None,
            texture_path: texture_path.into(),
            z_override: None,
        }
    }

    /// Sets an explicit Z coordinate for rendering this layer.
    pub fn with_z(mut self, z: f32) -> Self {
        self.z_override = Some(z);
        self
    }

    /// Returns the explicit Z override if one was configured for this layer.
    pub fn z_override(&self) -> Option<f32> {
        self.z_override
    }

    pub fn new_from_base_tile(width: usize, height: usize, base_tile: GroundTileType) -> Self {
        let mut tiles: Vec<Vec<Option<GroundTileType>>> = vec![];
        for _i in 0..width {
            let mut row: Vec<Option<GroundTileType>> = vec![];
            for _j in 0..height {
                let tile = base_tile.clone();
                row.push(Some(tile));
            }

            tiles.push(row);
        }

        Self {
            tiles,
            raw_indices: None,
            layer_size: (width, height),
            default_tile: Some(base_tile),
            texture_path: String::from("tiles/prairie.png"),
            z_override: None,
        }
    }

    /// Returns the asset path of the tilesheet texture used by this layer.
    pub fn texture_path(&self) -> &str {
        &self.texture_path
    }

    pub fn get_size(&self) -> (usize, usize) {
        self.layer_size
    }

    pub fn get_tile_type_at(&self, x: usize, y: usize) -> Option<GroundTileType> {
        if let Some(row) = self.tiles.get(x) {
            if let Some(val) = row.get(y) {
                return val.clone();
            }
        }

        None
    }

    /// Returns the tile texture index at `(x, y)` regardless of whether the layer uses
    /// `GroundTileType` or raw tile indices.
    pub fn get_tile_index_at(&self, x: usize, y: usize) -> Option<u32> {
        if let Some(raw) = &self.raw_indices {
            return raw.get(x).and_then(|row| row.get(y)).copied().flatten();
        }
        if self.texture_path == "tiles/prairie.png" || self.texture_path == "tiles/badlands.png" {
            return self
                .get_tile_type_at(x, y)
                .map(|t| t.to_single_sheet_index());
        }
        self.get_tile_type_at(x, y).map(u32::from)
    }

    pub fn set_tile_type_at(&mut self, x: usize, y: usize, tile_type: GroundTileType) {
        self.tiles[x][y] = Some(tile_type);
    }

    /// Clears any tile at `(x, y)` to `None`.
    pub fn clear_tile_at(&mut self, x: usize, y: usize) {
        self.tiles[x][y] = None;
    }

    /// Sets a raw tile texture index at `(x, y)` for custom-tilesheet layers.
    pub fn set_tile_index_at(&mut self, x: usize, y: usize, index: u32) {
        if let Some(raw) = &mut self.raw_indices {
            raw[x][y] = Some(index);
        }
    }

    pub fn get_default_tile_type(&self) -> Option<GroundTileType> {
        self.default_tile.clone()
    }
}

#[derive(Default, Resource)]
pub struct LayerStack {
    /// A stack of layers to be rendered, the lower (i.e. closer to the ground) ones pushed on first
    stack: Vec<Layer>,
}

impl LayerStack {
    pub fn new() -> Self {
        Self { stack: vec![] }
    }

    // pub fn add_layer(&mut self, to_add: Layer) {
    //     self.stack.push(to_add);
    // }

    pub fn add_layers(&mut self, to_add: Vec<Layer>) {
        for layer in to_add {
            self.stack.push(layer);
        }
    }

    pub fn get_layer_at_level(&self, level: usize) -> Option<&Layer> {
        self.stack.get(level)
    }

    pub fn get_num_layers(&self) -> usize {
        self.stack.len()
    }
}

/// A builder object for ground layers.
/// Note that this should not be used for anything other than ground layers, since they are somewhat
/// special in that they have coverage throughout the entire map. The other layers may have gaps in
/// them, which should be built on a per-entity, rather than per-layer, basis.
///
/// Another important consideration is that in some cases, this will actually produce _two_
/// composited layers: the ground layer, and the ground "decoration" layer.
#[derive(Clone)]
pub struct GroundLayerBuilder {
    ground_layer: Layer,
    badlands_ground_layer: Layer,
    has_badlands_ground: bool,
    woodland_ground_layer: Layer,
    has_woodland_ground: bool,
    water_layer: Layer,
    has_water_layer: bool,
    ground_decoration_layer: Layer,
    badlands_decoration_layer: Layer,
    has_badlands_decoration: bool,
    elevated_prairie_layer: Layer,
    has_elevated_prairie: bool,
    elevated_woodland_layer: Layer,
    has_elevated_woodland: bool,
    elevated_badlands_layer: Layer,
    has_elevated_badlands: bool,
    edge_map: HashMap<(GroundTileType, EdgeDirection), GroundTileType>,
}

impl GroundLayerBuilder {
    pub fn new(width: usize, height: usize, base_type: GroundTileType) -> Self {
        let ground_layer = Layer::new_from_base_tile(width, height, base_type)
            .with_z(WorldLayer::Ground.base_z());
        let badlands_ground_layer = Layer::new_raw(width, height, "tiles/badlands.png")
            .with_z(WorldLayer::Ground.base_z() + 0.5);
        let woodland_ground_layer = Layer::new_raw(width, height, "tiles/ground_woodland.png")
            .with_z(WorldLayer::Ground.base_z() + 1.0);
        let water_layer = Layer::new_raw(width, height, "tiles/watergrass.png")
            .with_z(WorldLayer::GroundDecoration1.base_z());
        let ground_decoration_layer =
            Layer::new(width, height).with_z(WorldLayer::Foundation.base_z());
        let badlands_decoration_layer = Layer::new_raw(width, height, "tiles/badlands.png")
            .with_z(WorldLayer::Foundation.base_z() + 1.0);
        let elevated_prairie_layer = Layer::new_raw(width, height, "tiles/elevated-prairie.png")
            .with_z(WorldLayer::Foundation.base_z() + 10.0);
        let elevated_woodland_layer = Layer::new_raw(width, height, "tiles/elevated-woodland.png")
            .with_z(WorldLayer::Foundation.base_z() + 11.0);
        let elevated_badlands_layer = Layer::new_raw(width, height, "tiles/elevated-badlands.png")
            .with_z(WorldLayer::Foundation.base_z() + 12.0);
        GroundLayerBuilder {
            ground_layer,
            badlands_ground_layer,
            has_badlands_ground: false,
            woodland_ground_layer,
            has_woodland_ground: false,
            water_layer,
            has_water_layer: false,
            ground_decoration_layer,
            badlands_decoration_layer,
            has_badlands_decoration: false,
            elevated_prairie_layer,
            has_elevated_prairie: false,
            elevated_woodland_layer,
            has_elevated_woodland: false,
            elevated_badlands_layer,
            has_elevated_badlands: false,
            edge_map: HashMap::new(),
        }
    }

    /// Populates biome-specific `Flat` and `Hill` ground tiles and auto-tiled `Water`
    /// shoreline transitions on `"tiles/watergrass.png"`.
    pub fn apply_biomes_and_elevation(
        &mut self,
        elevation_map: &ElevationMap,
        biome_map: &BiomeMap,
        rng: &mut impl Rng,
    ) -> Self {
        let (width, height) = self.ground_layer.get_size();
        let is_water = |tx: isize, ty: isize| -> bool {
            if tx < 0 || ty < 0 || tx >= width as isize || ty >= height as isize {
                // Treat out-of-bounds as water so rivers/lakes reaching the edge stay open.
                return true;
            }
            elevation_map.get(tx as usize, ty as usize) == Some(Elevation::Water)
        };

        let is_badlands_ground = |tx: usize, ty: usize| -> bool {
            let elev = elevation_map.get(tx, ty).unwrap_or(Elevation::Flat);
            if elev == Elevation::Water
                || biome_map.get(tx, ty).unwrap_or(Biome::Prairie) != Biome::Badlands
            {
                return false;
            }
            // Keep a 1-tile green riverbank next to water so watergrass.png blends smoothly
            // before transitioning into Badlands rocky dirt.
            let ix = tx as isize;
            let iy = ty as isize;
            for dy in -1_isize..=1 {
                for dx in -1_isize..=1 {
                    if !is_water(ix + dx, iy + dy) {
                        continue;
                    }
                    let nx = ix + dx;
                    let ny = iy + dy;
                    if nx >= 0 && ny >= 0 && nx < width as isize && ny < height as isize {
                        return false;
                    }
                }
            }
            true
        };

        for y in 0..height {
            for x in 0..width {
                let biome = biome_map.get(x, y).unwrap_or(Biome::Prairie);
                let elev = elevation_map.get(x, y).unwrap_or(Elevation::Flat);
                let effective_biome = if biome == Biome::Badlands && !is_badlands_ground(x, y) {
                    Biome::Prairie
                } else {
                    biome
                };

                let ground_tile = match (effective_biome, elev) {
                    (Biome::Prairie, Elevation::Flat | Elevation::Water) => {
                        match rng.gen_range(0..100) {
                            0..=3 => GroundTileType::GrassAlternate1,
                            4..=7 => GroundTileType::GrassAlternate2,
                            8..=11 => GroundTileType::GrassAlternate3,
                            _ => GroundTileType::Grass,
                        }
                    }
                    (Biome::Woodland, Elevation::Flat | Elevation::Water) => {
                        match rng.gen_range(0..100) {
                            0..=14 => GroundTileType::GrassAlternate1,
                            15..=29 => GroundTileType::GrassAlternate2,
                            30..=44 => GroundTileType::GrassAlternate3,
                            _ => GroundTileType::Grass,
                        }
                    }
                    (Biome::Badlands, Elevation::Flat | Elevation::Water) => {
                        match rng.gen_range(0..100) {
                            0..=7 => GroundTileType::RockyDirtAlternate1,
                            8..=15 => GroundTileType::RockyDirtAlternate2,
                            16..=23 => GroundTileType::RockyDirtAlternate3,
                            _ => GroundTileType::RockyDirt,
                        }
                    }
                    (Biome::Prairie | Biome::Woodland, Elevation::Hill) => {
                        match rng.gen_range(0..100) {
                            0..=14 => GroundTileType::GrassAlternate1,
                            15..=29 => GroundTileType::GrassAlternate2,
                            _ => GroundTileType::Grass,
                        }
                    }
                    (Biome::Badlands, Elevation::Hill) => GroundTileType::RockyDirtAlternate3,
                };
                self.ground_layer.set_tile_type_at(x, y, ground_tile.clone());
                match effective_biome {
                    Biome::Badlands => {
                        self.badlands_ground_layer
                            .set_tile_index_at(x, y, ground_tile.to_single_sheet_index());
                        self.has_badlands_ground = true;
                    }
                    Biome::Woodland => {
                        self.woodland_ground_layer
                            .set_tile_index_at(x, y, ground_tile.into());
                        self.has_woodland_ground = true;
                    }
                    Biome::Prairie => {}
                }

                if elev == Elevation::Hill {
                    let is_hill = |tx: isize, ty: isize| -> bool {
                        if tx < 0 || ty < 0 || tx >= width as isize || ty >= height as isize {
                            return false;
                        }
                        elevation_map.get(tx as usize, ty as usize) == Some(Elevation::Hill)
                    };

                    let ix = x as isize;
                    let iy = y as isize;
                    let n = is_hill(ix, iy + 1);
                    let s = is_hill(ix, iy - 1);
                    let w = is_hill(ix - 1, iy);
                    let e = is_hill(ix + 1, iy);
                    let nw = is_hill(ix - 1, iy + 1);
                    let ne = is_hill(ix + 1, iy + 1);
                    let sw = is_hill(ix - 1, iy - 1);
                    let se = is_hill(ix + 1, iy - 1);
                    let nw2 = is_hill(ix - 1, iy + 2);
                    let ne2 = is_hill(ix + 1, iy + 2);
                    let sw2 = is_hill(ix - 1, iy - 2);
                    let se2 = is_hill(ix + 1, iy - 2);
                    let s2 = is_hill(ix, iy - 2);

                    let step1_l = w && sw && !sw2 && !(e && se && !se2);
                    let step1_r = e && se && !se2 && !(w && sw && !sw2);

                    let top_tile = if !n && !w {
                        ElevatedTile::TopLeft
                    } else if !n && !e {
                        ElevatedTile::TopRight
                    } else if !n {
                        ElevatedTile::Top
                    } else if !s && !w && !nw && nw2 {
                        ElevatedTile::BottomLeftWithCliffBase
                    } else if !s && !e && !ne && ne2 {
                        ElevatedTile::BottomRightWithCliffBase
                    } else if !s && !w && !nw {
                        ElevatedTile::BottomLeft
                    } else if !s && !e && !ne {
                        ElevatedTile::BottomRight
                    } else if !s && step1_l {
                        ElevatedTile::BottomStepLeft
                    } else if !s && step1_r {
                        ElevatedTile::BottomStepRight
                    } else if !s {
                        ElevatedTile::Bottom
                    } else if !w && nw {
                        ElevatedTile::LeftWithCliff
                    } else if !e && ne {
                        ElevatedTile::RightWithCliff
                    } else if !w && nw2 {
                        ElevatedTile::LeftWithCliffBase
                    } else if !e && ne2 {
                        ElevatedTile::RightWithCliffBase
                    } else if !w {
                        ElevatedTile::Left
                    } else if !e {
                        ElevatedTile::Right
                    } else if !sw && s2 {
                        ElevatedTile::InnerBottomLeft
                    } else if !se && s2 {
                        ElevatedTile::InnerBottomRight
                    } else if !nw {
                        ElevatedTile::InnerTopLeft
                    } else if !ne {
                        ElevatedTile::InnerTopRight
                    } else {
                        ElevatedTile::Center
                    };

                    let (elev_layer, flag) = match effective_biome {
                        Biome::Prairie => (
                            &mut self.elevated_prairie_layer,
                            &mut self.has_elevated_prairie,
                        ),
                        Biome::Woodland => (
                            &mut self.elevated_woodland_layer,
                            &mut self.has_elevated_woodland,
                        ),
                        Biome::Badlands => (
                            &mut self.elevated_badlands_layer,
                            &mut self.has_elevated_badlands,
                        ),
                    };
                    elev_layer.set_tile_index_at(x, y, top_tile.into());
                    *flag = true;

                    // Render the vertical cliff face and base shadow immediately south of hill edges.
                    if !s && y > 0 && elevation_map.get(x, y - 1) == Some(Elevation::Flat) {
                        let lower_r = !e && !se && ne;
                        let lower_l = !w && !sw && nw;

                        let cliff_tile = if !w && !nw && !sw {
                            ElevatedTile::CliffLeft
                        } else if !e && !ne && !se {
                            ElevatedTile::CliffRight
                        } else if step1_l && lower_r {
                            ElevatedTile::CliffStepDiagRight
                        } else if step1_r && lower_l {
                            ElevatedTile::CliffStepDiagLeft
                        } else if step1_l {
                            ElevatedTile::CliffStepUpperLeft
                        } else if step1_r {
                            ElevatedTile::CliffStepUpperRight
                        } else if lower_r {
                            ElevatedTile::CliffStepLowerRight
                        } else if lower_l {
                            ElevatedTile::CliffStepLowerLeft
                        } else {
                            ElevatedTile::CliffCenter
                        };
                        elev_layer.set_tile_index_at(x, y - 1, cliff_tile.into());

                        if y > 1 && elevation_map.get(x, y - 2) == Some(Elevation::Flat) {
                            let base_tile = if !w && !nw && !sw {
                                ElevatedTile::CliffBaseLeft
                            } else if !e && !ne && !se {
                                ElevatedTile::CliffBaseRight
                            } else if lower_r {
                                ElevatedTile::CliffBaseStepRight
                            } else if lower_l {
                                ElevatedTile::CliffBaseStepLeft
                            } else {
                                ElevatedTile::CliffBaseCenter
                            };
                            elev_layer.set_tile_index_at(x, y - 2, base_tile.into());
                        }
                    }
                }

                if elev == Elevation::Water {
                    // Never float map-border grass edges on top of impassable water tiles.
                    self.ground_decoration_layer.clear_tile_at(x, y);
                    self.has_water_layer = true;
                    let ix = x as isize;
                    let iy = y as isize;
                    let n = is_water(ix, iy + 1);
                    let s = is_water(ix, iy - 1);
                    let w = is_water(ix - 1, iy);
                    let e = is_water(ix + 1, iy);

                    let water_tile = if !n && !w {
                        WaterShoreTile::OuterTopLeft
                    } else if !n && !e {
                        WaterShoreTile::OuterTopRight
                    } else if !s && !w {
                        WaterShoreTile::OuterBottomLeft
                    } else if !s && !e {
                        WaterShoreTile::OuterBottomRight
                    } else if !n {
                        WaterShoreTile::EdgeTop
                    } else if !s {
                        WaterShoreTile::EdgeBottom
                    } else if !w {
                        WaterShoreTile::EdgeLeft
                    } else if !e {
                        WaterShoreTile::EdgeRight
                    } else if !is_water(ix + 1, iy - 1) {
                        WaterShoreTile::IslandTopLeft
                    } else if !is_water(ix - 1, iy - 1) {
                        WaterShoreTile::IslandTopRight
                    } else if !is_water(ix + 1, iy + 1) {
                        WaterShoreTile::IslandBottomLeft
                    } else if !is_water(ix - 1, iy + 1) {
                        WaterShoreTile::IslandBottomRight
                    } else {
                        match rng.gen_range(0..24) {
                            0 => WaterShoreTile::Ripple1,
                            1 => WaterShoreTile::Ripple2,
                            2 => WaterShoreTile::Ripple3,
                            _ => WaterShoreTile::Center,
                        }
                    };

                    self.water_layer.set_tile_index_at(x, y, water_tile.into());
                } else {
                    // Add rocky dirt edge transitions onto grass tiles bordering Badlands dirt.
                    let is_dirt = |tx: isize, ty: isize| -> bool {
                        if tx < 0 || ty < 0 || tx >= width as isize || ty >= height as isize {
                            return false;
                        }
                        is_badlands_ground(tx as usize, ty as usize)
                    };

                    if effective_biome != Biome::Badlands {
                        let ix = x as isize;
                        let iy = y as isize;
                        let dirt_n = is_dirt(ix, iy + 1);
                        let dirt_s = is_dirt(ix, iy - 1);
                        let dirt_w = is_dirt(ix - 1, iy);
                        let dirt_e = is_dirt(ix + 1, iy);

                        let transition = match (dirt_n, dirt_s, dirt_w, dirt_e) {
                            (true, false, true, false) => {
                                Some(GroundTileType::RockyDirtEdgeInsideTopLeft)
                            }
                            (true, false, false, true) => {
                                Some(GroundTileType::RockyDirtEdgeInsideTopRight)
                            }
                            (false, true, true, false) => {
                                Some(GroundTileType::RockyDirtEdgeInsideBottomLeft)
                            }
                            (false, true, false, true) => {
                                Some(GroundTileType::RockyDirtEdgeInsideBottomRight)
                            }
                            (true, false, false, false) => Some(GroundTileType::RockyDirtEdgeBottom),
                            (false, true, false, false) => Some(GroundTileType::RockyDirtEdgeTop),
                            (false, false, true, false) => Some(GroundTileType::RockyDirtEdgeRight),
                            (false, false, false, true) => Some(GroundTileType::RockyDirtEdgeLeft),
                            (false, false, false, false) => {
                                if is_dirt(ix - 1, iy + 1) {
                                    Some(GroundTileType::RockyDirtEdgeOutsideBottomRight)
                                } else if is_dirt(ix + 1, iy + 1) {
                                    Some(GroundTileType::RockyDirtEdgeOutsideBottomLeft)
                                } else if is_dirt(ix - 1, iy - 1) {
                                    Some(GroundTileType::RockyDirtEdgeOutsideTopRight)
                                } else if is_dirt(ix + 1, iy - 1) {
                                    Some(GroundTileType::RockyDirtEdgeOutsideTopLeft)
                                } else {
                                    None
                                }
                            }
                            _ => None,
                        };

                        if let Some(edge_tile) = transition {
                            // Preserve existing map-border edge tiles on the outermost ring.
                            if self.ground_decoration_layer.get_tile_type_at(x, y).is_none() {
                                self.badlands_decoration_layer
                                    .set_tile_index_at(x, y, edge_tile.to_single_sheet_index());
                                self.has_badlands_decoration = true;
                            }
                        }
                    }
                }
            }
        }

        self.clone()
    }

    pub fn add_alternative_for(
        &mut self,
        ground_type: GroundTileType,
        alternative_type: GroundTileType,
        percent: f64,
        rng: &mut impl Rng,
    ) -> Self {
        let map_size = self.ground_layer.get_size();
        for i in 0..map_size.0 {
            for j in 0..map_size.1 {
                if let Some(tile_type_at_position) = self.ground_layer.get_tile_type_at(i, j) {
                    if tile_type_at_position == ground_type {
                        let random_num = rng.gen_range(0.0..1.0);
                        if random_num < percent {
                            self.ground_layer
                                .set_tile_type_at(i, j, alternative_type.clone());
                        }
                    }
                }
            }
        }

        self.clone()
    }

    pub fn add_edges_and_corner_tiles_for_base_tile(
        &mut self,
        base_tile: GroundTileType,
        edge_tiles: Vec<(EdgeDirection, GroundTileType)>,
    ) -> Self {
        for edge_tile_pair in edge_tiles {
            self.add_edge_type_for_tile(base_tile.clone(), edge_tile_pair.0, edge_tile_pair.1);
        }

        self.clone()
    }

    pub fn add_edge_type_for_tile(
        &mut self,
        base_tile: GroundTileType,
        direction: EdgeDirection,
        edge_tile_type: GroundTileType,
    ) -> Self {
        self.edge_map
            .insert((base_tile.clone(), direction), edge_tile_type);

        if let Some(default_tile) = self.ground_layer.get_default_tile_type() {
            if base_tile == default_tile {
                self.adjust_tiles_for_edges_of_map()
            }
        }

        self.clone()
    }

    fn adjust_tiles_for_edges_of_map(&mut self) {
        self.replace_tiles_along_edge(EdgeDirection::Top);
        self.replace_tiles_along_edge(EdgeDirection::Bottom);
        self.replace_tiles_along_edge(EdgeDirection::Left);
        self.replace_tiles_along_edge(EdgeDirection::Right);

        self.replace_tiles_in_corners_of_map();
    }

    // fn decorate_edge_tiles_differing_from_base(
    //     &mut self,
    //     base_tile: GroundTileType,
    //     replacement_tiles: (
    //         // Top
    //         GroundTileType,
    //         // Right
    //         GroundTileType,
    //         // Bottom
    //         GroundTileType,
    //         // Left
    //         GroundTileType,
    //     ),
    // ) -> Self {
    //     let (width, height) = self.ground_layer.get_size();
    //     for i in 1..width - 1 {
    //         for j in 1..height - 1 {
    //             // If i, j is our base tile and the tile below us (i, j-1) is something else
    //             // then add a decorator (bottom) to the top of the tile below us.
    //             if let Some(current_tile) = self.ground_layer.get_tile_type_at(i, j) {
    //                 if let Some(tile_below) = self.ground_layer.get_tile_type_at(i, j - 1) {
    //                     if current_tile == base_tile && current_tile != tile_below {
    //                         // info!("Setting ground decoration layer for bottom tile!");
    //                         self.ground_decoration_layer.set_tile_type_at(
    //                             i,
    //                             j - 1,
    //                             replacement_tiles.2.clone(),
    //                         );
    //                     }
    //                 }

    //                 if let Some(tile_right) = self.ground_layer.get_tile_type_at(i + 1, j) {
    //                     if current_tile == base_tile && current_tile != tile_right {
    //                         self.ground_decoration_layer.set_tile_type_at(
    //                             i + 1,
    //                             j,
    //                             replacement_tiles.1.clone(),
    //                         );
    //                     }
    //                 }
    //             }
    //         }
    //     }

    //     self.clone()
    // }

    fn replace_tiles_along_edge(&mut self, direction: EdgeDirection) {
        let map_size = self.ground_layer.get_size();
        if map_size.0 < 2 || map_size.1 < 2 {
            return;
        }
        if let Some(default_tile) = self.ground_layer.get_default_tile_type() {
            if let Some(replacement_tile) = self.edge_map.get(&(default_tile, direction.clone())) {
                if direction == EdgeDirection::Top || direction == EdgeDirection::Bottom {
                    let y_value = if direction == EdgeDirection::Top {
                        map_size.1 - 1
                    } else {
                        0
                    };

                    for i in 0..map_size.0 {
                        self.ground_decoration_layer
                            .set_tile_type_at(i, y_value, replacement_tile.clone());
                    }
                } else if direction == EdgeDirection::Left || direction == EdgeDirection::Right {
                    let x_value = if direction == EdgeDirection::Right {
                        map_size.0 - 1
                    } else {
                        0
                    };

                    for j in 0..map_size.1 {
                        self.ground_decoration_layer
                            .set_tile_type_at(x_value, j, replacement_tile.clone());
                    }
                }
            }
        }
    }

    fn replace_tiles_in_corners_of_map(&mut self) {
        let map_size = self.ground_layer.get_size();
        if map_size.0 < 2 || map_size.1 < 2 {
            return;
        }
        if let Some(base_tile_type) = self.ground_layer.get_default_tile_type() {
            let top_left = self
                .edge_map
                .get(&(base_tile_type.clone(), EdgeDirection::OutsideTopLeft));
            let tile_type = top_left.unwrap_or(&GroundTileType::Grass);
            self.ground_decoration_layer
                .set_tile_type_at(0, map_size.1 - 1, tile_type.clone());

            let top_right = self
                .edge_map
                .get(&(base_tile_type.clone(), EdgeDirection::OutsideTopRight));
            let tile_type = top_right.unwrap_or(&GroundTileType::Grass);
            self.ground_decoration_layer
                .set_tile_type_at(map_size.0 - 1, map_size.1 - 1, tile_type.clone());

            let bottom_left = self
                .edge_map
                .get(&(base_tile_type.clone(), EdgeDirection::OutsideBottomLeft));
            let tile_type = bottom_left.unwrap_or(&GroundTileType::Grass);
            self.ground_decoration_layer
                .set_tile_type_at(0, 0, tile_type.clone());

            let bottom_right = self
                .edge_map
                .get(&(base_tile_type.clone(), EdgeDirection::OutsideBottomRight));
            let tile_type = bottom_right.unwrap_or(&GroundTileType::Grass);
            self.ground_decoration_layer
                .set_tile_type_at(map_size.0 - 1, 0, tile_type.clone());
        }
    }

    /// Generate another set of base tiles, on top of the initial one, based on noise generation
    /// and a cellular automata model.
    pub fn generate_variegated_base(
        &mut self,
        tile_type: GroundTileType,
        rng: &mut StdRng,
    ) -> Self {
        let map_size = self.ground_layer.get_size();

        let map = MapgenMapBuilder::new(map_size.0, map_size.1)
            .with(DrunkardsWalk::new(
                mapgen::drunkard::DrunkSpawnMode::Random,
                22,
                0.25,
                1,
                mapgen::Symmetry::None,
            ))
            // .with(NoiseGenerator::new(0.665))
            // .with(CellularAutomata::new())
            // .with(AreaStartingPosition::new(XStart::CENTER, YStart::CENTER))
            .build_with_rng(rng);

        for i in 2..map_size.0.saturating_sub(2) {
            for j in 2..map_size.1.saturating_sub(2) {
                let single_index = (j * map_size.0) + i;
                if map.tiles[single_index] == TileType::Floor {
                    self.ground_layer.set_tile_type_at(i, j, tile_type.clone());
                }
            }
        }

        self.clone()
    }

    // Replace an inside top-left corner of one tile type with another tile type.
    //
    // An "inside top left" corner is defined as a tile at (x, y) with a defined type where the
    // next right-most tile (x+1, y) is of the same type, as is the tile just beneath it (x, y-1),
    // but where the tile diagonally down and to the right (x+1, y-1) is of a different type.
    //
    // NOTE: This algorithm is correct, BUT we actually want to draw ON TOP OF the existing tile in
    //       that's diagonally adjacent.
    // pub fn replace_inside_top_left_corners(
    //     &mut self,
    //     base_tile_type: GroundTileType,
    //     inside_corner_type: GroundTileType,
    // ) -> Self {
    //     let map_size = self.ground_layer.get_size();

    //     for i in 0..map_size.0 - 1 {
    //         for j in 0..map_size.1 - 1 {
    //             if self.ground_layer.get_tile_type_at(i, j).unwrap() != base_tile_type {
    //                 continue;
    //             }

    //             let next_right_tile = self.ground_layer.get_tile_type_at(i + 1, j);
    //             let next_bottom_tile = self.ground_layer.get_tile_type_at(i, j + 1);
    //             let next_diagonally_bottom_right_tile =
    //                 self.ground_layer.get_tile_type_at(i + 1, j - 1);

    //             // Bail if any of them are none.
    //             if next_right_tile.is_none()
    //                 || next_bottom_tile.is_none()
    //                 || next_diagonally_bottom_right_tile.is_none()
    //             {
    //                 continue;
    //             }

    //             if next_right_tile.unwrap() != base_tile_type
    //                 && next_bottom_tile.unwrap() == base_tile_type
    //                 && next_diagonally_bottom_right_tile.unwrap() != base_tile_type
    //             {
    //                 // info!("Adding inside corner to ground decoration layer!");
    //                 self.ground_decoration_layer.set_tile_type_at(
    //                     i + 1,
    //                     j - 1,
    //                     inside_corner_type.clone(),
    //                 );
    //             }
    //         }
    //     }

    //     self.clone()
    // }

    /// Returns the ordered list of populated tilemap layers for rendering.
    pub fn build(&self) -> Vec<Layer> {
        let mut layers = vec![self.ground_layer.clone()];
        if self.has_water_layer {
            layers.push(self.water_layer.clone());
        }
        layers.push(self.ground_decoration_layer.clone());
        if self.has_badlands_ground {
            layers.push(self.badlands_ground_layer.clone());
        }
        if self.has_badlands_decoration {
            layers.push(self.badlands_decoration_layer.clone());
        }
        if self.has_woodland_ground {
            layers.push(self.woodland_ground_layer.clone());
        }
        if self.has_elevated_prairie {
            layers.push(self.elevated_prairie_layer.clone());
        }
        if self.has_elevated_woodland {
            layers.push(self.elevated_woodland_layer.clone());
        }
        if self.has_elevated_badlands {
            layers.push(self.elevated_badlands_layer.clone());
        }
        layers
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resources::world_gen::WorldSize;
    use bevy::{app::App, ecs::system::RunSystemOnce};

    #[test]
    fn ground_layer_builder_is_deterministic_for_same_world_gen_params() {
        let params = WorldGenParams {
            seed: 987654321,
            world_size: WorldSize::Custom {
                width: 48,
                height: 32,
            },
            ..Default::default()
        };

        let build_layers = || {
            let (w, h) = params.dimensions();
            let mut rng = params.create_rng();
            GroundLayerBuilder::new(w, h, GroundTileType::Grass)
                .generate_variegated_base(GroundTileType::RockyDirt, &mut rng)
                .add_alternative_for(
                    GroundTileType::Grass,
                    GroundTileType::GrassAlternate1,
                    0.05,
                    &mut rng,
                )
                .build()
        };

        let first = build_layers();
        let second = build_layers();

        assert_eq!(first[0].get_size(), (48, 32));
        for x in 0..48 {
            for y in 0..32 {
                assert_eq!(
                    first[0].get_tile_type_at(x, y),
                    second[0].get_tile_type_at(x, y),
                    "tile mismatch at ({x}, {y})"
                );
            }
        }
    }

    #[test]
    fn sync_world_coordinates_uses_world_gen_params_dimensions() {
        let mut app = App::new();
        app.insert_resource(WorldGenParams {
            world_size: WorldSize::Small,
            ..Default::default()
        });

        app.world_mut()
            .run_system_once(sync_world_coordinates)
            .expect("sync_world_coordinates runs");

        let coords = app.world().resource::<WorldCoordinates>();
        let expected_half_w = (160.0 * TILE_MAP_TILE_WIDTH) / 2.0;
        let expected_half_h = (160.0 * TILE_MAP_TILE_HEIGHT) / 2.0;
        assert_eq!(coords.get_min_x(), -expected_half_w);
        assert_eq!(coords.get_max_x(), expected_half_w);
        assert_eq!(coords.get_min_y(), -expected_half_h);
        assert_eq!(coords.get_max_y(), expected_half_h);
    }

    #[test]
    fn ground_layer_builder_clears_outer_ring_and_places_edges_inward() {
        let params = WorldGenParams {
            seed: 42,
            world_size: WorldSize::Custom {
                width: 16,
                height: 16,
            },
            ..Default::default()
        };
        let (w, h) = params.dimensions();
        let mut rng = params.create_rng();

        let layers = GroundLayerBuilder::new(w, h, GroundTileType::Grass)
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
            .generate_variegated_base(GroundTileType::RockyDirt, &mut rng)
            .add_alternative_for(
                GroundTileType::Grass,
                GroundTileType::GrassAlternate1,
                0.05,
                &mut rng,
            )
            .build();

        let ground = &layers[0];
        let decoration = &layers[1];
        assert_eq!(ground.get_tile_type_at(0, 0), Some(GroundTileType::Grass));
        assert_eq!(ground.get_tile_type_at(15, 15), Some(GroundTileType::Grass));
        assert_eq!(
            decoration.get_tile_type_at(0, 0),
            Some(GroundTileType::GrassEdgeOutsideBottomLeft)
        );
        assert_eq!(
            decoration.get_tile_type_at(8, 0),
            Some(GroundTileType::GrassEdgeBottom)
        );
        assert_eq!(
            decoration.get_tile_type_at(15, 15),
            Some(GroundTileType::GrassEdgeOutsideTopRight)
        );
    }

    #[test]
    fn ground_layer_builder_renders_biomes_and_water_shorelines() {
        let params = WorldGenParams {
            seed: 42,
            world_size: WorldSize::Custom {
                width: 16,
                height: 16,
            },
            biome_count: 3,
            ..Default::default()
        };
        let (w, h) = params.dimensions();
        let hm = HeightMap::from_raw(w, h, vec![0.5; w * h]);
        let mut elev = ElevationMap::from_height_map_with_densities(&hm, 0.0, 0.0, 0);
        // 3x3 lake at x=4..=6, y=4..=6
        for y in 4..=6 {
            for x in 4..=6 {
                elev.set(x, y, Elevation::Water);
            }
        }
        let biomes = BiomeMap::generate(&hm, &params);
        let mut rng = params.create_rng();

        let layers = GroundLayerBuilder::new(w, h, GroundTileType::Grass)
            .apply_biomes_and_elevation(&elev, &biomes, &mut rng)
            .build();

        assert!(layers.len() >= 3);
        let water_layer = &layers[1];
        assert_eq!(water_layer.texture_path(), "tiles/watergrass.png");
        // Center of 3x3 lake is (5, 5)
        let center_idx = water_layer.get_tile_index_at(5, 5).unwrap();
        assert!(
            [
                WaterShoreTile::Center as u32,
                WaterShoreTile::Ripple1 as u32,
                WaterShoreTile::Ripple2 as u32,
                WaterShoreTile::Ripple3 as u32,
            ]
            .contains(&center_idx)
        );
        // Top-left corner of lake in Bevy (y=6 is top/north, x=4 is left/west)
        assert_eq!(
            water_layer.get_tile_index_at(4, 6),
            Some(WaterShoreTile::OuterTopLeft as u32)
        );
        // Bottom-right corner of lake (y=4 is bottom/south, x=6 is right/east)
        assert_eq!(
            water_layer.get_tile_index_at(6, 4),
            Some(WaterShoreTile::OuterBottomRight as u32)
        );
    }

    #[test]
    fn water_shoreline_renders_island_bottom_right_at_concave_nw_bend() {
        let params = WorldGenParams {
            seed: 42,
            world_size: WorldSize::Custom {
                width: 8,
                height: 8,
            },
            ..Default::default()
        };
        let hm = HeightMap::from_raw(8, 8, vec![0.5; 64]);
        let mut elev = ElevationMap::from_height_map_with_densities(&hm, 0.0, 0.0, 0);
        // Left channel: x=0..=3, y=1..=3; Upper-right channel: x=3..=7, y=2..=4
        // Tile (3, 3) has N=(3,4) Water, W=(2,3) Water, S=(3,2) Water, E=(4,3) Water, NW=(2,4) Flat!
        for x in 0..=3 {
            for y in 1..=3 {
                elev.set(x, y, Elevation::Water);
            }
        }
        for x in 3..=7 {
            for y in 2..=4 {
                elev.set(x, y, Elevation::Water);
            }
        }
        let biomes = BiomeMap::generate(&hm, &params);
        let mut rng = params.create_rng();
        let layers = GroundLayerBuilder::new(8, 8, GroundTileType::Grass)
            .apply_biomes_and_elevation(&elev, &biomes, &mut rng)
            .build();

        assert_eq!(
            layers[1].get_tile_index_at(3, 3),
            Some(WaterShoreTile::IslandBottomRight as u32)
        );
    }

    #[test]
    fn resolve_water_pinches_eliminates_opposite_diagonal_land_corners() {
        let hm = HeightMap::from_raw(6, 5, vec![0.5; 30]);
        let mut elev = ElevationMap::from_height_map_with_densities(&hm, 0.0, 0.0, 0);
        // Reproduce the exact F3 bend:
        // y=1: x=0..=2 Water; y=2: x=0..=5 Water; y=3: x=2..=5 Water.
        for x in 0..=2 {
            elev.set(x, 1, Elevation::Water);
        }
        for x in 0..=5 {
            elev.set(x, 2, Elevation::Water);
        }
        for x in 2..=5 {
            elev.set(x, 3, Elevation::Water);
        }

        elev.resolve_water_pinches();
        // NW of (2, 2) is (1, 3), which should be widened to Water so (2, 2) only has SE land.
        assert_eq!(elev.get(1, 3), Some(Elevation::Water));
    }

    #[test]
    fn elevated_hills_render_biome_specific_tilesheets() {
        let params = WorldGenParams {
            seed: 42,
            world_size: WorldSize::Custom {
                width: 12,
                height: 12,
            },
            biome_count: 3,
            ..Default::default()
        };
        let (w, h) = params.dimensions();
        let hm = HeightMap::from_raw(w, h, vec![0.5; w * h]);
        let mut elev = ElevationMap::from_height_map_with_densities(&hm, 0.0, 0.0, 0);
        // 3x3 hill plateau at x=4..=6, y=5..=7
        for y in 5..=7 {
            for x in 4..=6 {
                elev.set(x, y, Elevation::Hill);
            }
        }
        let biomes = BiomeMap::generate(&hm, &params);
        let mut rng = params.create_rng();

        let layers = GroundLayerBuilder::new(w, h, GroundTileType::Grass)
            .apply_biomes_and_elevation(&elev, &biomes, &mut rng)
            .build();

        let elevated_layers: Vec<&Layer> = layers
            .iter()
            .filter(|l| {
                matches!(
                    l.texture_path(),
                    "tiles/elevated-prairie.png" | "tiles/elevated-woodland.png" | "tiles/elevated-badlands.png"
                )
            })
            .collect();
        assert!(!elevated_layers.is_empty());

        // Center of the 3x3 hill (5, 6) must have ElevatedTile::Center in one of the elevated layers.
        let has_center = elevated_layers
            .iter()
            .any(|l| l.get_tile_index_at(5, 6) == Some(ElevatedTile::Center as u32));
        assert!(has_center);

        // Southern cliff face below (5, 5) at (5, 4) must have ElevatedTile::CliffCenter.
        let has_cliff = elevated_layers
            .iter()
            .any(|l| l.get_tile_index_at(5, 4) == Some(ElevatedTile::CliffCenter as u32));
        assert!(has_cliff);
    }

    #[test]
    fn all_three_biomes_render_their_own_elevated_tilesheets() {
        let params = WorldGenParams {
            seed: 42,
            world_size: WorldSize::Custom {
                width: 30,
                height: 30,
            },
            biome_count: 3,
            ..Default::default()
        };
        let (w, h) = params.dimensions();
        let hm = HeightMap::from_raw(w, h, vec![0.5; w * h]);
        let biomes = BiomeMap::generate(&hm, &params);
        let mut elev = ElevationMap::from_height_map_with_densities(&hm, 0.0, 0.0, 0);

        // Find a 3x3 interior anchor inside each of the three biomes and place a 3x3 hill there.
        let mut anchors = Vec::new();
        for target in [Biome::Prairie, Biome::Woodland, Biome::Badlands] {
            let mut found = None;
            'search: for cy in 3..(h - 3) {
                for cx in 3..(w - 3) {
                    let all_match = (cy - 2..=cy + 1).all(|y| {
                        (cx - 1..=cx + 1).all(|x| biomes.get(x, y) == Some(target))
                    });
                    if all_match {
                        found = Some((cx, cy));
                        break 'search;
                    }
                }
            }
            let (cx, cy) = found.expect("expected contiguous block for each biome");
            for y in (cy - 1)..=(cy + 1) {
                for x in (cx - 1)..=(cx + 1) {
                    elev.set(x, y, Elevation::Hill);
                }
            }
            anchors.push((target, cx, cy));
        }

        let mut rng = params.create_rng();
        let layers = GroundLayerBuilder::new(w, h, GroundTileType::Grass)
            .apply_biomes_and_elevation(&elev, &biomes, &mut rng)
            .build();

        for (biome, cx, cy) in anchors {
            let expected_path = match biome {
                Biome::Prairie => "tiles/elevated-prairie.png",
                Biome::Woodland => "tiles/elevated-woodland.png",
                Biome::Badlands => "tiles/elevated-badlands.png",
            };
            let layer = layers
                .iter()
                .find(|l| l.texture_path() == expected_path)
                .unwrap_or_else(|| panic!("missing elevated layer {expected_path}"));

            assert_eq!(
                layer.get_tile_index_at(cx, cy),
                Some(ElevatedTile::Center as u32),
                "expected Center tile for {biome:?}"
            );
            assert_eq!(
                layer.get_tile_index_at(cx, cy - 2),
                Some(ElevatedTile::CliffCenter as u32),
                "expected CliffCenter tile for {biome:?}"
            );
        }
    }

    #[test]
    fn stepped_southern_cliff_edges_use_step_transition_tiles() {
        let params = WorldGenParams {
            seed: 1,
            world_size: WorldSize::Custom {
                width: 14,
                height: 12,
            },
            biome_count: 1,
            ..Default::default()
        };
        let (w, h) = params.dimensions();
        let hm = HeightMap::from_raw(w, h, vec![0.5; w * h]);
        let biomes = BiomeMap::generate(&hm, &params);
        let mut elev = ElevationMap::from_height_map_with_densities(&hm, 0.0, 0.0, 0);

        // Build a plateau whose southern edge steps down in the middle and back up on the right:
        // cols 2..=3: y in 6..=9 (higher left)
        // cols 4..=6: y in 5..=9 (lower middle -> step-up-left at col 3/4, step-up-right at col 6/7)
        // cols 7..=8: y in 6..=9 (higher right)
        for y in 6..=9 {
            for x in 2..=8 {
                elev.set(x, y, Elevation::Hill);
            }
        }
        for x in 4..=6 {
            elev.set(x, 5, Elevation::Hill);
        }

        let mut rng = params.create_rng();
        let layers = GroundLayerBuilder::new(w, h, GroundTileType::Grass)
            .apply_biomes_and_elevation(&elev, &biomes, &mut rng)
            .build();

        let elevated_layers: Vec<&Layer> = layers
            .iter()
            .filter(|l| l.texture_path().starts_with("tiles/elevated-"))
            .collect();
        let tile_at = |x: usize, y: usize| -> Option<u32> {
            elevated_layers
                .iter()
                .find_map(|l| l.get_tile_index_at(x, y))
        };

        // Step-up to the left between col 3 (higher) and col 4 (lower):
        assert_eq!(tile_at(3, 6), Some(ElevatedTile::BottomStepRight as u32));
        assert_eq!(tile_at(3, 5), Some(ElevatedTile::CliffStepUpperRight as u32));
        assert_eq!(tile_at(4, 4), Some(ElevatedTile::CliffStepLowerLeft as u32));
        assert_eq!(tile_at(4, 3), Some(ElevatedTile::CliffBaseStepLeft as u32));

        // Step-up to the right between col 6 (lower) and col 7 (higher):
        assert_eq!(tile_at(7, 6), Some(ElevatedTile::BottomStepLeft as u32));
        assert_eq!(tile_at(7, 5), Some(ElevatedTile::CliffStepUpperLeft as u32));
        assert_eq!(tile_at(6, 4), Some(ElevatedTile::CliffStepLowerRight as u32));
        assert_eq!(tile_at(6, 3), Some(ElevatedTile::CliffBaseStepRight as u32));
    }

    #[test]
    fn diagonal_staircase_cliff_uses_combined_diagonal_step_tiles() {
        let params = WorldGenParams {
            seed: 1,
            world_size: WorldSize::Custom {
                width: 12,
                height: 12,
            },
            biome_count: 1,
            ..Default::default()
        };
        let (w, h) = params.dimensions();
        let hm = HeightMap::from_raw(w, h, vec![0.5; w * h]);
        let biomes = BiomeMap::generate(&hm, &params);
        let mut elev = ElevationMap::from_height_map_with_densities(&hm, 0.0, 0.0, 0);

        // 1-tile-per-column diagonal staircase ascending to the northeast.
        for x in 2..=6 {
            let min_y = x + 1;
            for y in min_y..=9 {
                elev.set(x, y, Elevation::Hill);
            }
        }

        let mut rng = params.create_rng();
        let layers = GroundLayerBuilder::new(w, h, GroundTileType::Grass)
            .apply_biomes_and_elevation(&elev, &biomes, &mut rng)
            .build();

        let elevated_layers: Vec<&Layer> = layers
            .iter()
            .filter(|l| l.texture_path().starts_with("tiles/elevated-"))
            .collect();
        let tile_at = |x: usize, y: usize| -> Option<u32> {
            elevated_layers
                .iter()
                .find_map(|l| l.get_tile_index_at(x, y))
        };

        // Interior staircase step at (4, 5) has both an upper-left step and a lower-right step.
        assert_eq!(tile_at(4, 5), Some(ElevatedTile::BottomStepLeft as u32));
        assert_eq!(tile_at(4, 4), Some(ElevatedTile::CliffStepDiagRight as u32));
        assert_eq!(tile_at(4, 3), Some(ElevatedTile::CliffBaseStepRight as u32));
    }

    #[test]
    fn two_tile_vertical_cliff_jump_uses_vertical_rim_and_rocky_edge_tiles() {
        let params = WorldGenParams {
            seed: 1,
            world_size: WorldSize::Custom {
                width: 12,
                height: 12,
            },
            biome_count: 1,
            ..Default::default()
        };
        let (w, h) = params.dimensions();
        let hm = HeightMap::from_raw(w, h, vec![0.5; w * h]);
        let biomes = BiomeMap::generate(&hm, &params);
        let mut elev = ElevationMap::from_height_map_with_densities(&hm, 0.0, 0.0, 0);

        // Matches the 2-tile vertical jump pattern:
        // cols 1..=3: y in 2..=9 (extends south past the jump)
        // col 4:      y in 5..=9 (2 tiles higher than col 3's cliff)
        // col 5:      y in 7..=9 (2 tiles higher than col 4's cliff)
        for y in 2..=9 {
            for x in 1..=3 {
                elev.set(x, y, Elevation::Hill);
            }
        }
        for y in 5..=9 {
            elev.set(4, y, Elevation::Hill);
        }
        for y in 7..=9 {
            elev.set(5, y, Elevation::Hill);
        }

        let mut rng = params.create_rng();
        let layers = GroundLayerBuilder::new(w, h, GroundTileType::Grass)
            .apply_biomes_and_elevation(&elev, &biomes, &mut rng)
            .build();

        let elevated_layers: Vec<&Layer> = layers
            .iter()
            .filter(|l| l.texture_path().starts_with("tiles/elevated-"))
            .collect();
        let tile_at = |x: usize, y: usize| -> Option<u32> {
            elevated_layers
                .iter()
                .find_map(|l| l.get_tile_index_at(x, y))
        };

        // At col 3 (vertical eastern rim meeting col 4's cliff): uses LPC inner-corner trio 21/33/45.
        assert_eq!(tile_at(3, 5), Some(ElevatedTile::InnerBottomRight as u32));
        assert_eq!(tile_at(3, 4), Some(ElevatedTile::RightWithCliff as u32));
        assert_eq!(tile_at(3, 3), Some(ElevatedTile::RightWithCliffBase as u32));

        // At col 4, y=5: BottomRightWithCliffBase connects to col 5's cliff base above-right.
        assert_eq!(
            tile_at(4, 5),
            Some(ElevatedTile::BottomRightWithCliffBase as u32)
        );
        assert_eq!(tile_at(4, 4), Some(ElevatedTile::CliffRight as u32));
        assert_eq!(tile_at(4, 3), Some(ElevatedTile::CliffBaseRight as u32));
    }
}
