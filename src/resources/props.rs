//! Procedural biome- and elevation-driven placement of static world props.

use bevy::{math::Vec2, prelude::Resource};
use rand::{rngs::StdRng, Rng, SeedableRng};

use crate::plugins::layer::WorldLayer;

use super::{
    biomes::{Biome, BiomeMap},
    elevation::{Elevation, ElevationMap},
    world::{PlayerSpawn, WorldCoordinates},
    world_gen::WorldGenParams,
};

/// Asset path for the deciduous tree static entity definition.
pub const DECIDUOUS_TREE_ASSET: &str = "sprites/static/world/deciduous-tree-1.entity.json";
/// Asset path for the pine tree static entity definition.
pub const PINE_TREE_ASSET: &str = "sprites/static/world/pine-tree-1.entity.json";
/// Asset path for the boulder static entity definition.
pub const BOULDER_ASSET: &str = "sprites/static/world/boulder-1.entity.json";
/// Asset path for the wildflower patch decorative entity definition.
pub const WILDFLOWER_PATCH_ASSET: &str = "sprites/static/world/wildflower-patch-1.entity.json";

/// Tile clearance radius around the player spawn where no props are placed.
pub const SPAWN_CLEARING_RADIUS: usize = 4;

/// Minimum Chebyshev tile distance between solid props (trees and boulders).
pub const SOLID_MIN_SPACING: usize = 3;

/// Minimum Chebyshev tile distance between non-blocking ground decorations.
pub const DECOR_MIN_SPACING: usize = 2;

/// Number of border tiles kept clear around the outer edge of the map.
const MAP_BORDER_MARGIN: usize = 2;

/// Maximum sub-tile world-space jitter (in pixels) applied to prop positions.
const POSITION_JITTER_PX: f32 = 6.0;

/// Salt mixed into `WorldGenParams::seed` so prop placement RNG is independent of terrain RNG.
const PROP_RNG_SALT: u64 = 0x5052_4F50_535F_3736;

/// Ground-anchor Y offsets matching each `.entity.json`'s `y_sort_offset` so the trunk/base
/// sits cleanly on the validated tile rather than drifting south into water or cliffs.
const DECIDUOUS_TREE_ANCHOR_Y: f32 = 96.0;
const PINE_TREE_ANCHOR_Y: f32 = 104.0;
const BOULDER_ANCHOR_Y: f32 = 24.0;

/// A single procedurally placed static world prop ready to be spawned as a `PendingEntity`.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldPropPlacement {
    /// Asset path to the `.entity.json` definition.
    pub asset_path: &'static str,
    /// Tile coordinates `(x, y)` where the prop's ground anchor is placed.
    pub tile: (usize, usize),
    /// World-space sprite center position (offset upward by the asset's `y_sort_offset`).
    pub position: Vec2,
    /// Target [`WorldLayer`] for rendering and collision/Y-sorting.
    pub layer: WorldLayer,
}

/// Collection of procedural static prop placements generated for the current world.
#[derive(Debug, Clone, Default, Resource)]
pub struct WorldPropPlacements {
    placements: Vec<WorldPropPlacement>,
}

impl WorldPropPlacements {
    /// Procedurally generates deterministic prop placements from `elevation_map`, `biome_map`,
    /// `player_spawn`, and `params`.
    ///
    /// Props are placed on eligible [`Elevation::Flat`] tiles (excluding southern cliff faces and
    /// shorelines for solid props) and interior [`Elevation::Hill`] plateaus, while keeping
    /// [`Elevation::Water`] and a clearing around `player_spawn` free of obstacles.
    pub fn generate(
        elevation_map: &ElevationMap,
        biome_map: &BiomeMap,
        world_coords: &WorldCoordinates,
        player_spawn: &PlayerSpawn,
        params: &WorldGenParams,
        tile_width: f32,
        tile_height: f32,
    ) -> Self {
        let width = elevation_map.width();
        let height = elevation_map.height();
        if width <= MAP_BORDER_MARGIN * 2 || height <= MAP_BORDER_MARGIN * 2 {
            return Self::default();
        }

        let mut rng = StdRng::seed_from_u64(params.seed ^ PROP_RNG_SALT);
        let forest_density = params.clamped_forest_density();

        let mut solid_occupied = vec![false; width * height];
        let mut decor_occupied = vec![false; width * height];
        let mut placements = Vec::new();

        for y in MAP_BORDER_MARGIN..(height - MAP_BORDER_MARGIN) {
            for x in MAP_BORDER_MARGIN..(width - MAP_BORDER_MARGIN) {
                if is_within_clearing((x, y), player_spawn.tile, SPAWN_CLEARING_RADIUS) {
                    continue;
                }

                let elev = elevation_map.get(x, y).unwrap_or(Elevation::Flat);
                let is_hill = match elev {
                    Elevation::Water => continue,
                    Elevation::Flat => {
                        if is_southern_cliff_face(elevation_map, x, y) {
                            continue;
                        }
                        false
                    }
                    Elevation::Hill => {
                        if !is_interior_hill(elevation_map, x, y) {
                            continue;
                        }
                        true
                    }
                };

                let biome = biome_map.get(x, y).unwrap_or(Biome::Prairie);
                let tile_center =
                    world_coords.tile_to_world_center(x, y, tile_width, tile_height);

                // Attempt to place a solid prop (tree or boulder) if spacing and water clearance allow.
                let near_water = !is_hill && has_adjacent_water(elevation_map, x, y);
                if !near_water
                    && !has_neighbor_within(&solid_occupied, width, height, x, y, SOLID_MIN_SPACING)
                {
                    if let Some((asset_path, anchor_y)) =
                        roll_solid_prop(biome, is_hill, forest_density, &mut rng)
                    {
                        let jitter = Vec2::new(
                            rng.gen_range(-POSITION_JITTER_PX..=POSITION_JITTER_PX),
                            rng.gen_range(-POSITION_JITTER_PX..=POSITION_JITTER_PX),
                        );
                        solid_occupied[y * width + x] = true;
                        placements.push(WorldPropPlacement {
                            asset_path,
                            tile: (x, y),
                            position: tile_center + Vec2::new(0.0, anchor_y) + jitter,
                            layer: WorldLayer::Entity,
                        });
                        continue;
                    }
                }

                // Attempt to place a non-blocking ground decoration (wildflower patch).
                if !solid_occupied[y * width + x]
                    && !has_neighbor_within(&decor_occupied, width, height, x, y, DECOR_MIN_SPACING)
                {
                    let decor_chance = wildflower_probability(biome, is_hill);
                    if decor_chance > 0.0 && rng.gen::<f32>() < decor_chance {
                        let jitter = Vec2::new(
                            rng.gen_range(-POSITION_JITTER_PX..=POSITION_JITTER_PX),
                            rng.gen_range(-POSITION_JITTER_PX..=POSITION_JITTER_PX),
                        );
                        decor_occupied[y * width + x] = true;
                        placements.push(WorldPropPlacement {
                            asset_path: WILDFLOWER_PATCH_ASSET,
                            tile: (x, y),
                            position: tile_center + jitter,
                            layer: WorldLayer::GroundDecoration2,
                        });
                    }
                }
            }
        }

        Self { placements }
    }

    /// Returns all generated prop placements as a slice.
    pub fn placements(&self) -> &[WorldPropPlacement] {
        &self.placements
    }

    /// Returns the number of generated prop placements.
    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.placements.len()
    }

    /// Returns `true` when no props were placed.
    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.placements.is_empty()
    }
}

/// Rolls a biome- and elevation-weighted solid prop `(asset_path, anchor_y_offset)`.
fn roll_solid_prop(
    biome: Biome,
    is_hill: bool,
    forest_density: f32,
    rng: &mut impl Rng,
) -> Option<(&'static str, f32)> {
    let (tree_chance, pine_share, boulder_chance) = match (biome, is_hill) {
        (Biome::Woodland, false) => (0.18 * forest_density, 0.70, 0.008),
        (Biome::Woodland, true) => (0.12 * forest_density, 0.80, 0.015),
        (Biome::Prairie, false) => (0.05 * forest_density, 0.15, 0.005),
        (Biome::Prairie, true) => (0.04 * forest_density, 0.25, 0.014),
        (Biome::Badlands, false) => (0.0, 0.0, 0.028),
        (Biome::Badlands, true) => (0.0, 0.0, 0.040),
    };

    let roll: f32 = rng.gen();
    if roll < tree_chance {
        if rng.gen::<f32>() < pine_share {
            Some((PINE_TREE_ASSET, PINE_TREE_ANCHOR_Y))
        } else {
            Some((DECIDUOUS_TREE_ASSET, DECIDUOUS_TREE_ANCHOR_Y))
        }
    } else if roll < tree_chance + boulder_chance {
        Some((BOULDER_ASSET, BOULDER_ANCHOR_Y))
    } else {
        None
    }
}

/// Returns the per-tile probability of spawning a wildflower patch for the given biome and elevation.
fn wildflower_probability(biome: Biome, is_hill: bool) -> f32 {
    match (biome, is_hill) {
        (Biome::Prairie, false) => 0.025,
        (Biome::Prairie, true) => 0.012,
        (Biome::Woodland, false) => 0.008,
        (Biome::Woodland, true) => 0.004,
        (Biome::Badlands, _) => 0.0,
    }
}

/// Returns `true` if `tile` lies within Chebyshev distance `radius` of `center`.
fn is_within_clearing(tile: (usize, usize), center: (usize, usize), radius: usize) -> bool {
    tile.0.abs_diff(center.0) <= radius && tile.1.abs_diff(center.1) <= radius
}

/// Returns `true` if `(x, y)` sits within the 2-tile vertical cliff face south of an [`Elevation::Hill`].
fn is_southern_cliff_face(elevation_map: &ElevationMap, x: usize, y: usize) -> bool {
    elevation_map.get(x, y + 1) == Some(Elevation::Hill)
        || elevation_map.get(x, y + 2) == Some(Elevation::Hill)
}

/// Returns `true` if `(x, y)` and all four cardinal neighbors are [`Elevation::Hill`], keeping
/// hill props inset from cliff rims.
fn is_interior_hill(elevation_map: &ElevationMap, x: usize, y: usize) -> bool {
    x > 0
        && y > 0
        && elevation_map.get(x, y + 1) == Some(Elevation::Hill)
        && elevation_map.get(x, y - 1) == Some(Elevation::Hill)
        && elevation_map.get(x - 1, y) == Some(Elevation::Hill)
        && elevation_map.get(x + 1, y) == Some(Elevation::Hill)
}

/// Returns `true` if any of the 4 cardinal neighbors of `(x, y)` is [`Elevation::Water`].
fn has_adjacent_water(elevation_map: &ElevationMap, x: usize, y: usize) -> bool {
    (x > 0 && elevation_map.get(x - 1, y) == Some(Elevation::Water))
        || elevation_map.get(x + 1, y) == Some(Elevation::Water)
        || (y > 0 && elevation_map.get(x, y - 1) == Some(Elevation::Water))
        || elevation_map.get(x, y + 1) == Some(Elevation::Water)
}

/// Returns `true` if any occupied cell in `grid` lies within Chebyshev distance `radius` of `(x, y)`.
fn has_neighbor_within(
    grid: &[bool],
    width: usize,
    height: usize,
    x: usize,
    y: usize,
    radius: usize,
) -> bool {
    let min_x = x.saturating_sub(radius);
    let max_x = (x + radius).min(width - 1);
    let min_y = y.saturating_sub(radius);
    let max_y = (y + radius).min(height - 1);
    for ny in min_y..=max_y {
        let row = ny * width;
        for nx in min_x..=max_x {
            if grid[row + nx] {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resources::{
        elevation::HeightMap,
        world_gen::{WorldGenParams, WorldSize},
    };

    fn make_test_world(
        params: &WorldGenParams,
    ) -> (ElevationMap, BiomeMap, WorldCoordinates, PlayerSpawn) {
        let (w, h) = params.dimensions();
        let hm = HeightMap::generate(params);
        let elev = ElevationMap::from_height_map(&hm, params);
        let biomes = BiomeMap::generate(&hm, params);
        let coords = WorldCoordinates::new(32.0, 32.0, w, h);
        let spawn = PlayerSpawn::from_elevation_map(&elev, &coords, 32.0, 32.0);
        (elev, biomes, coords, spawn)
    }

    #[test]
    fn prop_generation_is_deterministic_for_same_seed() {
        let params = WorldGenParams {
            seed: 0xABCD_1234,
            world_size: WorldSize::Custom {
                width: 64,
                height: 64,
            },
            ..Default::default()
        };
        let (elev, biomes, coords, spawn) = make_test_world(&params);

        let first =
            WorldPropPlacements::generate(&elev, &biomes, &coords, &spawn, &params, 32.0, 32.0);
        let second =
            WorldPropPlacements::generate(&elev, &biomes, &coords, &spawn, &params, 32.0, 32.0);

        assert!(!first.is_empty());
        assert_eq!(first.placements(), second.placements());
    }

    #[test]
    fn props_never_spawn_on_water_cliff_faces_or_player_spawn_clearing() {
        let params = WorldGenParams {
            seed: 42,
            world_size: WorldSize::Custom {
                width: 80,
                height: 80,
            },
            forest_density: 0.8,
            ..Default::default()
        };
        let (elev, biomes, coords, spawn) = make_test_world(&params);
        let props =
            WorldPropPlacements::generate(&elev, &biomes, &coords, &spawn, &params, 32.0, 32.0);

        assert!(!props.is_empty());
        for p in props.placements() {
            let (tx, ty) = p.tile;
            let e = elev.get(tx, ty).expect("prop tile should be in bounds");
            assert_ne!(e, Elevation::Water, "prop spawned on water at ({tx}, {ty})");
            assert!(
                !is_within_clearing((tx, ty), spawn.tile, SPAWN_CLEARING_RADIUS),
                "prop spawned inside player spawn clearing at ({tx}, {ty})"
            );
            if e == Elevation::Flat {
                assert!(
                    !is_southern_cliff_face(&elev, tx, ty),
                    "prop spawned on southern cliff face at ({tx}, {ty})"
                );
            } else if e == Elevation::Hill {
                assert!(
                    is_interior_hill(&elev, tx, ty),
                    "hill prop spawned on cliff rim at ({tx}, {ty})"
                );
            }
        }
    }

    #[test]
    fn zero_forest_density_spawns_no_trees() {
        let params = WorldGenParams {
            seed: 99,
            world_size: WorldSize::Custom {
                width: 64,
                height: 64,
            },
            forest_density: 0.0,
            ..Default::default()
        };
        let (elev, biomes, coords, spawn) = make_test_world(&params);
        let props =
            WorldPropPlacements::generate(&elev, &biomes, &coords, &spawn, &params, 32.0, 32.0);

        for p in props.placements() {
            assert_ne!(p.asset_path, DECIDUOUS_TREE_ASSET);
            assert_ne!(p.asset_path, PINE_TREE_ASSET);
        }
    }

    #[test]
    fn solid_props_respect_minimum_spacing_and_spawn_on_hills() {
        let params = WorldGenParams {
            seed: 7,
            world_size: WorldSize::Custom {
                width: 64,
                height: 64,
            },
            forest_density: 0.75,
            ..Default::default()
        };
        let (w, h) = params.dimensions();
        let hm = HeightMap::from_raw(w, h, vec![0.5; w * h]);
        let biomes = BiomeMap::generate(&hm, &params);
        let mut elev = ElevationMap::from_height_map_with_densities(&hm, 0.0, 0.0, 0);

        // Place a large 24x24 hill plateau in the upper-right quadrant.
        for y in 34..58 {
            for x in 34..58 {
                elev.set(x, y, Elevation::Hill);
            }
        }
        let coords = WorldCoordinates::new(32.0, 32.0, w, h);
        let spawn = PlayerSpawn::from_elevation_map(&elev, &coords, 32.0, 32.0);

        let props =
            WorldPropPlacements::generate(&elev, &biomes, &coords, &spawn, &params, 32.0, 32.0);

        let solid: Vec<&WorldPropPlacement> = props
            .placements()
            .iter()
            .filter(|p| p.layer == WorldLayer::Entity)
            .collect();
        assert!(!solid.is_empty());

        let has_hill_prop = props
            .placements()
            .iter()
            .any(|p| elev.get(p.tile.0, p.tile.1) == Some(Elevation::Hill));
        assert!(has_hill_prop, "expected at least one prop on interior hill plateau");

        for i in 0..solid.len() {
            for j in (i + 1)..solid.len() {
                let dx = solid[i].tile.0.abs_diff(solid[j].tile.0);
                let dy = solid[i].tile.1.abs_diff(solid[j].tile.1);
                assert!(
                    dx.max(dy) > SOLID_MIN_SPACING,
                    "solid props at {:?} and {:?} violated minimum spacing",
                    solid[i].tile,
                    solid[j].tile
                );
            }
        }
    }

    #[test]
    fn badlands_spawns_only_boulders_and_wildflowers_use_ground_decoration_layer() {
        let params = WorldGenParams {
            seed: 123,
            world_size: WorldSize::Custom {
                width: 80,
                height: 80,
            },
            forest_density: 0.6,
            ..Default::default()
        };
        let (elev, biomes, coords, spawn) = make_test_world(&params);
        let props =
            WorldPropPlacements::generate(&elev, &biomes, &coords, &spawn, &params, 32.0, 32.0);

        for p in props.placements() {
            let biome = biomes.get(p.tile.0, p.tile.1).unwrap();
            if biome == Biome::Badlands {
                assert_eq!(
                    p.asset_path, BOULDER_ASSET,
                    "Badlands should only spawn boulders, found {}",
                    p.asset_path
                );
            }
            if p.asset_path == WILDFLOWER_PATCH_ASSET {
                assert_eq!(p.layer, WorldLayer::GroundDecoration2);
            } else {
                assert_eq!(p.layer, WorldLayer::Entity);
            }
        }
    }
}
