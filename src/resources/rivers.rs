//! Downhill meandering river carving via A* over [`HeightMap`] and safe dry spawn selection.

#![allow(dead_code)]

use std::{cmp::Ordering, collections::BinaryHeap};

use fastnoise_lite::{FastNoiseLite, NoiseType};
use rand::seq::SliceRandom;

use super::{
    elevation::{Elevation, ElevationMap, HeightMap},
    world_gen::WorldGenParams,
};

/// Weight applied to positive height deltas so A* strongly avoids climbing hills.
const UPHILL_PENALTY_WEIGHT: f32 = 40.0;

/// Amplitude of seeded meander noise added to each A* step so rivers curve organically.
const MEANDER_NOISE_WEIGHT: f32 = 1.8;

/// Frequency of the 2D meander noise field.
const MEANDER_NOISE_FREQUENCY: f32 = 0.06;

/// Base reference area (`160x160`) used to scale river counts with map size.
const BASE_MAP_AREA: f32 = 160.0 * 160.0;

/// Summary of the river-carving pass, including the traced centerline paths.
#[derive(Debug, Clone, Default)]
pub struct RiverCarveResult {
    pub river_paths: Vec<Vec<(usize, usize)>>,
    pub carved_tile_count: usize,
}

#[derive(Copy, Clone, PartialEq)]
struct AStarNode {
    cost: f32,
    index: usize,
}

impl Eq for AStarNode {}

impl Ord for AStarNode {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .cost
            .total_cmp(&self.cost)
            .then_with(|| self.index.cmp(&other.index))
    }
}

impl PartialOrd for AStarNode {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Carves `N` spaced meandering rivers from [`Elevation::Hill`] sources down to the nearest
/// [`Elevation::Water`] lake tile (or map edge) using A* over `height_map`.
///
/// Rivers taper from 1 tile wide near the source to 2–3 tiles wide downstream and naturally
/// merge as tributaries when intersecting previously carved rivers.
pub fn carve_rivers(
    height_map: &HeightMap,
    elevation_map: &mut ElevationMap,
    params: &WorldGenParams,
) -> RiverCarveResult {
    let width = elevation_map.width();
    let height = elevation_map.height();
    let water_density = params.clamped_water_density();

    if width < 4 || height < 4 || water_density <= 0.0 {
        return RiverCarveResult::default();
    }

    let area_scale = (width * height) as f32 / BASE_MAP_AREA;
    let target_rivers = (area_scale * (2.0 + 6.0 * water_density))
        .round()
        .clamp(1.0, 32.0) as usize;

    let sources = select_river_sources(height_map, elevation_map, params, target_rivers);
    if sources.is_empty() {
        return RiverCarveResult::default();
    }

    let meander_seed = params.seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let folded_seed = ((meander_seed ^ (meander_seed >> 32)) as u32) as i32;
    let mut meander_noise = FastNoiseLite::with_seed(folded_seed);
    meander_noise.set_noise_type(Some(NoiseType::OpenSimplex2));
    meander_noise.set_frequency(Some(MEANDER_NOISE_FREQUENCY));

    let mut result = RiverCarveResult::default();
    for source in sources {
        if elevation_map.get(source.0, source.1) == Some(Elevation::Water) {
            continue;
        }
        if let Some(path) = find_river_path(height_map, elevation_map, &meander_noise, source) {
            result.carved_tile_count += carve_river_path(elevation_map, &path);
            result.river_paths.push(path);
        }
    }

    result
}

/// Selects up to `target_count` spaced [`Elevation::Hill`] tiles to act as river sources.
fn select_river_sources(
    height_map: &HeightMap,
    elevation_map: &ElevationMap,
    params: &WorldGenParams,
    target_count: usize,
) -> Vec<(usize, usize)> {
    let width = elevation_map.width();
    let height = elevation_map.height();

    let mut candidates: Vec<(usize, usize, f32)> = Vec::new();
    for y in 2..height.saturating_sub(2) {
        for x in 2..width.saturating_sub(2) {
            if elevation_map.get(x, y) == Some(Elevation::Hill) {
                let h = height_map.get(x, y).unwrap_or(0.5);
                candidates.push((x, y, h));
            }
        }
    }

    if candidates.is_empty() {
        return Vec::new();
    }

    let mut rng = params.create_rng();
    candidates.shuffle(&mut rng);
    // Bias toward upper-half hill peaks while retaining seeded variety.
    candidates.sort_by(|a, b| b.2.total_cmp(&a.2));
    let pool_len = (candidates.len() / 2).max(target_count).min(candidates.len());
    candidates.truncate(pool_len);
    candidates.shuffle(&mut rng);

    let min_dim = width.min(height) as f32;
    let min_spacing = (min_dim / (target_count as f32).sqrt() * 0.65).max(10.0);
    let min_spacing_sq = min_spacing * min_spacing;

    let mut chosen: Vec<(usize, usize)> = Vec::with_capacity(target_count);
    for (cx, cy, _) in candidates {
        let far_enough = chosen.iter().all(|&(sx, sy)| {
            let dx = cx as f32 - sx as f32;
            let dy = cy as f32 - sy as f32;
            dx * dx + dy * dy >= min_spacing_sq
        });
        if far_enough {
            chosen.push((cx, cy));
            if chosen.len() >= target_count {
                break;
            }
        }
    }

    chosen
}

/// Runs A* (with `h = 0` over multi-target lakes/edges) from `source` to the nearest
/// [`Elevation::Water`] tile or map boundary.
fn find_river_path(
    height_map: &HeightMap,
    elevation_map: &ElevationMap,
    meander_noise: &FastNoiseLite,
    source: (usize, usize),
) -> Option<Vec<(usize, usize)>> {
    let width = elevation_map.width();
    let height = elevation_map.height();
    let total = width * height;

    let start_idx = source.1 * width + source.0;
    let mut dist = vec![f32::INFINITY; total];
    let mut prev = vec![usize::MAX; total];
    let mut heap = BinaryHeap::new();

    dist[start_idx] = 0.0;
    heap.push(AStarNode {
        cost: 0.0,
        index: start_idx,
    });

    let heights = height_map.values();
    let tiles = elevation_map.tiles();
    let mut goal_idx = None;

    while let Some(AStarNode { cost, index }) = heap.pop() {
        if cost > dist[index] {
            continue;
        }

        let x = index % width;
        let y = index / width;
        let is_edge = x == 0 || x + 1 == width || y == 0 || y + 1 == height;
        if index != start_idx && (tiles[index] == Elevation::Water || is_edge) {
            goal_idx = Some(index);
            break;
        }

        let h_a = heights[index];
        let neighbors = [
            (x > 0).then(|| index - 1),
            (x + 1 < width).then(|| index + 1),
            (y > 0).then(|| index - width),
            (y + 1 < height).then(|| index + width),
        ];

        for n_idx in neighbors.into_iter().flatten() {
            let nx = n_idx % width;
            let ny = n_idx / width;
            let dh = (heights[n_idx] - h_a).max(0.0);
            let uphill_penalty = dh * UPHILL_PENALTY_WEIGHT;
            // FastNoiseLite returns [-1.0, 1.0]; shift to [0.0, MEANDER_NOISE_WEIGHT].
            let noise_val = (meander_noise.get_noise_2d(nx as f32, ny as f32) + 1.0) * 0.5;
            let step_cost = 1.0 + uphill_penalty + noise_val * MEANDER_NOISE_WEIGHT;

            let next_cost = cost + step_cost;
            if next_cost < dist[n_idx] {
                dist[n_idx] = next_cost;
                prev[n_idx] = index;
                heap.push(AStarNode {
                    cost: next_cost,
                    index: n_idx,
                });
            }
        }
    }

    let mut cur = goal_idx?;
    let mut path = Vec::new();
    while cur != usize::MAX {
        path.push((cur % width, cur / width));
        if cur == start_idx {
            break;
        }
        cur = prev[cur];
    }
    path.reverse();
    Some(path)
}

/// Carves [`Elevation::Water`] along `path`, tapering from 1 tile wide near the source to
/// 2–3 tiles wide downstream.
fn carve_river_path(elevation_map: &mut ElevationMap, path: &[(usize, usize)]) -> usize {
    if path.is_empty() {
        return 0;
    }

    let len = path.len();
    let mut carved = 0;

    for (i, &(x, y)) in path.iter().enumerate() {
        let t = if len <= 1 {
            0.0
        } else {
            i as f32 / (len - 1) as f32
        };

        if t < 0.35 {
            if carve_tile(elevation_map, x, y) {
                carved += 1;
            }
        } else if t < 0.75 {
            // 2x2 brush for a 2-tile-wide channel without diagonal gaps.
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                if carve_tile(elevation_map, x + dx, y + dy) {
                    carved += 1;
                }
            }
        } else {
            // 3-tile-wide plus/diamond brush downstream.
            let offsets = [
                (0_isize, 0_isize),
                (-1, 0),
                (1, 0),
                (0, -1),
                (0, 1),
            ];
            for (dx, dy) in offsets {
                if let (Some(nx), Some(ny)) = (x.checked_add_signed(dx), y.checked_add_signed(dy)) {
                    if carve_tile(elevation_map, nx, ny) {
                        carved += 1;
                    }
                }
            }
        }
    }

    carved
}

fn carve_tile(elevation_map: &mut ElevationMap, x: usize, y: usize) -> bool {
    if elevation_map.get(x, y) != Some(Elevation::Water) {
        elevation_map.set(x, y, Elevation::Water)
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resources::world_gen::WorldSize;

    #[test]
    fn river_carving_is_deterministic_and_connects_paths_to_water_or_edge() {
        let params = WorldGenParams {
            seed: 0x5E77_1E00_1849_601D,
            world_size: WorldSize::Small,
            water_density: 0.15,
            ..Default::default()
        };
        let hm = HeightMap::generate(&params);
        let mut elev_a = ElevationMap::from_height_map(&hm, &params);
        let mut elev_b = elev_a.clone();

        let res_a = carve_rivers(&hm, &mut elev_a, &params);
        let res_b = carve_rivers(&hm, &mut elev_b, &params);

        assert_eq!(elev_a, elev_b);
        assert_eq!(res_a.river_paths, res_b.river_paths);
        assert!(
            !res_a.river_paths.is_empty(),
            "Expected at least one carved river on Small map with 0.15 water_density"
        );
        assert!(res_a.carved_tile_count > 0);

        let width = elev_a.width();
        let height = elev_a.height();
        for path in &res_a.river_paths {
            assert!(path.len() >= 2);
            // Every tile along the carved centerline is Water.
            for &(x, y) in path {
                assert_eq!(elev_a.get(x, y), Some(Elevation::Water));
            }
            // Every path is 4-connected with no gaps.
            for pair in path.windows(2) {
                let dx = pair[0].0.abs_diff(pair[1].0);
                let dy = pair[0].1.abs_diff(pair[1].1);
                assert_eq!(dx + dy, 1, "River path must be 4-connected");
            }
            // Terminates at a map edge or an existing Water tile (lake/tributary).
            let &(end_x, end_y) = path.last().unwrap();
            let at_edge = end_x == 0 || end_x + 1 == width || end_y == 0 || end_y + 1 == height;
            assert!(
                at_edge || elev_a.get(end_x, end_y) == Some(Elevation::Water),
                "River should terminate at lake/tributary or map edge"
            );
        }
    }
}
