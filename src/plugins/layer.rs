use std::collections::HashMap;

use bevy::{
    app::{Plugin, Update},
    asset::{AssetServer, Assets, Handle},
    ecs::{component::Component, entity::Entity, system::Query},
    math::Vec2,
    prelude::{Commands, Res, Resource},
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
    resources::{
        elevation::{ElevationMap, HeightMap},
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
        app.add_systems(Update, (hydrate_spawned_entities, y_sort_entities));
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

        let grass_texture = asset_server.load("tiles/ground.png");

        let mut tile_storage = TileStorage::empty(tilemap_size);
        let tilemap_entity = commands.spawn_empty().id();

        for x in 0..width {
            for y in 0..height {
                if let Some(ground_type) = layer.get_tile_type_at(x as usize, y as usize) {
                    let tile_pos = TilePos { x, y };
                    let tile_entity = commands
                        .spawn((TileBundle {
                            position: tile_pos,
                            texture_index: TileTextureIndex(ground_type.into()),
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

        commands.entity(tilemap_entity).insert((
            tilemap_layer,
            TilemapBundle {
                grid_size,
                map_type,
                size: tilemap_size,
                storage: tile_storage,
                texture: TilemapTexture::Single(grass_texture),
                tile_size,
                anchor: TilemapAnchor::Center,
                transform: Transform::from_xyz(0.0, 0.0, tilemap_layer.base_z()),
                ..Default::default()
            },
        ));
    }
}

/// Output of the background world generation task, containing the rendered layer stack,
/// continuous heightmap, discrete elevation grid, and safe player spawn position.
pub struct GeneratedWorld {
    pub layer_stack: LayerStack,
    pub height_map: HeightMap,
    pub elevation_map: ElevationMap,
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

/// A layer that can be rendered to the screen.
#[derive(Clone)]
pub struct Layer {
    /// The size of the layer, (height, width), in tiles.
    /// NOTE: This may need to be changed to pixels (or other units) in the future if we want to
    ///       support layers that are more than just 32x32 tiles.
    layer_size: (usize, usize),
    // tiles: Vec<Vec<Option<Arc<&dyn RenderableTileType>>>>,
    tiles: Vec<Vec<Option<GroundTileType>>>,
    default_tile: Option<GroundTileType>,
}

impl Layer {
    /// Initialize an empty `Layer` with a specified width and height.
    pub fn new(width: usize, height: usize) -> Self {
        let tiles: Vec<Vec<Option<GroundTileType>>> = vec![vec![None; width]; height];

        Self {
            layer_size: (width, height),
            tiles,
            default_tile: None,
        }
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
            layer_size: (width, height),
            default_tile: Some(base_tile.clone()),
        }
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

    pub fn set_tile_type_at(&mut self, x: usize, y: usize, tile_type: GroundTileType) {
        self.tiles[x][y] = Some(tile_type.clone());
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
    ground_decoration_layer: Layer,
    edge_map: HashMap<(GroundTileType, EdgeDirection), GroundTileType>,
}

impl GroundLayerBuilder {
    pub fn new(width: usize, height: usize, base_type: GroundTileType) -> Self {
        let ground_layer = Layer::new_from_base_tile(width, height, base_type);
        let ground_decoration_layer = Layer::new(width, height);
        GroundLayerBuilder {
            ground_layer,
            ground_decoration_layer,
            edge_map: HashMap::new(),
        }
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

    pub fn build(&self) -> Vec<Layer> {
        vec![
            self.ground_layer.clone(),
            self.ground_decoration_layer.clone(),
        ]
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
}
