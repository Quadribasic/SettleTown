//! Downhill meandering river carving via A* over [`HeightMap`] and safe dry spawn selection.

#![allow(dead_code)]

use std::{cmp::Ordering, collections::BinaryHeap, path::Path};

use fastnoise_lite::{FastNoiseLite, NoiseType};
use image::{Rgb, RgbImage};
use rand::{seq::SliceRandom, Rng};

use super::{
    elevation::{Elevation, ElevationMap, HeightMap},
    world_gen::WorldGenParams,
};

/// Weight applied to positive height deltas so A* strongly avoids climbing hills.
const UPHILL_PENALTY_WEIGHT: f32 = 40.0;

/// Amplitude of seeded meander noise added to each tributary A* step.
const MEANDER_NOISE_WEIGHT: f32 = 2.4;

/// Frequency of the 2D meander noise field for tributaries.
const MEANDER_NOISE_FREQUENCY: f32 = 0.045;

/// Amplitude and frequency of meander noise for the main river so it forms broad, sweeping bends.
const MAIN_RIVER_MEANDER_WEIGHT: f32 = 5.5;
const MAIN_RIVER_MEANDER_FREQUENCY: f32 = 0.02;

/// Average radius of the circular brush for the main river (diameter ~8 tiles).
const MAIN_RIVER_BASE_RADIUS: f32 = 4.0;

/// Base reference area (`160x160`) used to scale tributary stream counts with map size.
const BASE_MAP_AREA: f32 = 160.0 * 160.0;

/// Default pixel size per tile when rendering a river/elevation PNG preview.
pub const DEFAULT_PREVIEW_TILE_PIXELS: u32 = 4;

const WATER_PREVIEW_RGB: Rgb<u8> = Rgb([36, 114, 200]);
const FLAT_PREVIEW_RGB: Rgb<u8> = Rgb([96, 168, 72]);
const HILL_PREVIEW_RGB: Rgb<u8> = Rgb([156, 132, 92]);
const SPAWN_PREVIEW_RGB: Rgb<u8> = Rgb([235, 64, 52]);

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

/// Carves a main ~8-tile-wide meandering river across the middle of the map, plus `N` spaced
/// tributary streams from [`Elevation::Hill`] sources down to the nearest [`Elevation::Water`]
/// tile (main river or lake) or map edge.
pub fn carve_rivers(
    height_map: &HeightMap,
    elevation_map: &mut ElevationMap,
    params: &WorldGenParams,
) -> RiverCarveResult {
    let width = elevation_map.width();
    let height = elevation_map.height();
    let water_density = params.clamped_water_density();

    if width < 8 || height < 8 || water_density <= 0.0 {
        return RiverCarveResult::default();
    }

    let mut result = RiverCarveResult::default();

    // 1. Carve the primary ~8-tile-wide river through the middle of the map.
    let main_seed = params.seed.wrapping_add(0xD1B5_4A32_D192_ED03);
    let folded_main_seed = ((main_seed ^ (main_seed >> 32)) as u32) as i32;
    let mut main_meander_noise = FastNoiseLite::with_seed(folded_main_seed);
    main_meander_noise.set_noise_type(Some(NoiseType::OpenSimplex2));
    main_meander_noise.set_frequency(Some(MAIN_RIVER_MEANDER_FREQUENCY));

    if let Some(main_path) =
        find_main_river_path(height_map, &main_meander_noise, params)
    {
        result.carved_tile_count += carve_wide_river_path(
            elevation_map,
            &main_path,
            &main_meander_noise,
        );
        result.river_paths.push(main_path);
    }

    // 2. Carve smaller tributary streams from hill sources into the main river or lakes.
    let area_scale = (width * height) as f32 / BASE_MAP_AREA;
    let target_tributaries = (area_scale * (4.0 + 10.0 * water_density))
        .round()
        .clamp(3.0, 28.0) as usize;

    let sources = select_river_sources(height_map, elevation_map, params, target_tributaries);
    if sources.is_empty() {
        return result;
    }

    let meander_seed = params.seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let folded_seed = ((meander_seed ^ (meander_seed >> 32)) as u32) as i32;
    let mut meander_noise = FastNoiseLite::with_seed(folded_seed);
    meander_noise.set_noise_type(Some(NoiseType::OpenSimplex2));
    meander_noise.set_frequency(Some(MEANDER_NOISE_FREQUENCY));

    for source in sources {
        if elevation_map.get(source.0, source.1) == Some(Elevation::Water) {
            continue;
        }
        if let Some(path) = find_river_path(height_map, elevation_map, &meander_noise, source) {
            result.carved_tile_count += carve_tributary_path(elevation_map, &path);
            result.river_paths.push(path);
        }
    }

    elevation_map.resolve_water_pinches();
    result
}

/// Routes the primary river across the middle of the map (West->East or South->North)
/// using A* over `height_map` with broad meander noise.
fn find_main_river_path(
    height_map: &HeightMap,
    meander_noise: &FastNoiseLite,
    params: &WorldGenParams,
) -> Option<Vec<(usize, usize)>> {
    let width = height_map.width();
    let height = height_map.height();
    let total = width * height;
    let mut rng = params.create_rng();

    let (start, goal) = match rng.gen_range(0..4) {
        // West -> East across the middle band
        0 => {
            let min_y = (height * 3 / 10).max(1);
            let max_y = (height * 7 / 10).min(height - 2).max(min_y);
            ((0, rng.gen_range(min_y..=max_y)), (width - 1, rng.gen_range(min_y..=max_y)))
        }
        // South -> North across the middle band
        1 => {
            let min_x = (width * 3 / 10).max(1);
            let max_x = (width * 7 / 10).min(width - 2).max(min_x);
            ((rng.gen_range(min_x..=max_x), 0), (rng.gen_range(min_x..=max_x), height - 1))
        }
        // North-West -> South-East diagonal
        2 => {
            let high_y_min = (height * 65 / 100).max(1);
            let high_y_max = (height * 92 / 100).min(height - 2).max(high_y_min);
            let low_y_min = (height * 8 / 100).max(1);
            let low_y_max = (height * 35 / 100).min(height - 2).max(low_y_min);
            (
                (0, rng.gen_range(high_y_min..=high_y_max)),
                (width - 1, rng.gen_range(low_y_min..=low_y_max)),
            )
        }
        // South-West -> North-East diagonal
        _ => {
            let low_y_min = (height * 8 / 100).max(1);
            let low_y_max = (height * 35 / 100).min(height - 2).max(low_y_min);
            let high_y_min = (height * 65 / 100).max(1);
            let high_y_max = (height * 92 / 100).min(height - 2).max(high_y_min);
            (
                (0, rng.gen_range(low_y_min..=low_y_max)),
                (width - 1, rng.gen_range(high_y_min..=high_y_max)),
            )
        }
    };

    let start_idx = start.1 * width + start.0;
    let goal_idx = goal.1 * width + goal.0;

    let mut g_score = vec![f32::INFINITY; total];
    let mut prev = vec![usize::MAX; total];
    let mut heap = BinaryHeap::new();

    g_score[start_idx] = 0.0;
    heap.push(AStarNode {
        cost: manhattan(start, goal),
        index: start_idx,
    });

    let heights = height_map.values();
    let mut reached = false;

    while let Some(AStarNode { index, .. }) = heap.pop() {
        if index == goal_idx {
            reached = true;
            break;
        }

        let x = index % width;
        let y = index / width;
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
            let noise_val = (meander_noise.get_noise_2d(nx as f32, ny as f32) + 1.0) * 0.5;
            let step_cost = 1.0 + uphill_penalty + noise_val * MAIN_RIVER_MEANDER_WEIGHT;

            let tentative_g = g_score[index] + step_cost;
            if tentative_g < g_score[n_idx] {
                g_score[n_idx] = tentative_g;
                prev[n_idx] = index;
                let f = tentative_g + manhattan((nx, ny), goal);
                heap.push(AStarNode {
                    cost: f,
                    index: n_idx,
                });
            }
        }
    }

    if !reached {
        return None;
    }

    let mut cur = goal_idx;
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

fn manhattan(a: (usize, usize), b: (usize, usize)) -> f32 {
    (a.0.abs_diff(b.0) + a.1.abs_diff(b.1)) as f32
}

/// Carves a main river channel along `path` with noise-modulated width averaging ~8 tiles
/// (minimum 2x2 tiles, expanding up to ~12 tiles in wider bends).
fn carve_wide_river_path(
    elevation_map: &mut ElevationMap,
    path: &[(usize, usize)],
    width_noise: &FastNoiseLite,
) -> usize {
    let mut carved = 0;
    for &(cx, cy) in path {
        // Noise in [-1.0, 1.0] modulates radius between ~1.5 (min 2-3 wide) and ~6.0 (~12 wide),
        // averaging ~4.0 (~8 tiles wide).
        let n = width_noise.get_noise_2d(cx as f32 * 1.5, cy as f32 * 1.5);
        let radius = (MAIN_RIVER_BASE_RADIUS + n * 2.2).round().clamp(1.0, 6.0) as isize;
        if radius <= 1 {
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                if carve_tile(elevation_map, cx + dx, cy + dy) {
                    carved += 1;
                }
            }
            continue;
        }

        let r_sq = radius * radius;
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                if dx * dx + dy * dy > r_sq {
                    continue;
                }
                if let (Some(nx), Some(ny)) =
                    (cx.checked_add_signed(dx), cy.checked_add_signed(dy))
                {
                    if carve_tile(elevation_map, nx, ny) {
                        carved += 1;
                    }
                }
            }
        }
    }
    carved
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
    let min_spacing = (min_dim / (target_count as f32).sqrt() * 0.45).max(8.0);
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

/// Carves [`Elevation::Water`] along a tributary `path` with at least a 2x2 channel so
/// shoreline auto-tiling always has clean opposing banks without overlapping grass.
fn carve_tributary_path(elevation_map: &mut ElevationMap, path: &[(usize, usize)]) -> usize {
    let mut carved = 0;
    for &(x, y) in path {
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            if carve_tile(elevation_map, x + dx, y + dy) {
                carved += 1;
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

/// Renders an [`ElevationMap`] into an RGB image where each tile is `tile_pixels x tile_pixels`
/// (with `y` flipped so north is at the top of the image).
pub fn render_elevation_preview_image(
    elevation_map: &ElevationMap,
    spawn_tile: Option<(usize, usize)>,
    tile_pixels: u32,
) -> RgbImage {
    let scale = tile_pixels.max(1);
    let width = elevation_map.width();
    let height = elevation_map.height();
    let mut img = RgbImage::new((width as u32) * scale, (height as u32) * scale);

    for y in 0..height {
        let img_y_base = ((height - 1 - y) as u32) * scale;
        for x in 0..width {
            let color = if spawn_tile == Some((x, y)) {
                SPAWN_PREVIEW_RGB
            } else {
                match elevation_map.get(x, y).unwrap_or(Elevation::Flat) {
                    Elevation::Water => WATER_PREVIEW_RGB,
                    Elevation::Flat => FLAT_PREVIEW_RGB,
                    Elevation::Hill => HILL_PREVIEW_RGB,
                }
            };

            let img_x_base = (x as u32) * scale;
            for py in 0..scale {
                for px in 0..scale {
                    img.put_pixel(img_x_base + px, img_y_base + py, color);
                }
            }
        }
    }

    img
}

/// Renders an [`ElevationMap`] to a PNG file on disk, creating parent directories if needed.
pub fn render_elevation_preview_png(
    elevation_map: &ElevationMap,
    spawn_tile: Option<(usize, usize)>,
    tile_pixels: u32,
    output_path: &Path,
) -> Result<(), image::ImageError> {
    if let Some(parent) = output_path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    let img = render_elevation_preview_image(elevation_map, spawn_tile, tile_pixels);
    img.save(output_path)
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

    #[test]
    fn elevation_preview_image_renders_4x4_blue_water_and_spawn_marker() {
        let hm = HeightMap::from_raw(4, 3, vec![0.5; 12]);
        let mut elev = ElevationMap::from_height_map_with_densities(&hm, 0.0, 0.0, 0);
        elev.set(1, 2, Elevation::Water);
        elev.set(3, 0, Elevation::Hill);

        let img = render_elevation_preview_image(&elev, Some((0, 0)), DEFAULT_PREVIEW_TILE_PIXELS);
        assert_eq!(img.dimensions(), (16, 12));

        // Tile (1, 2) is at y = 2 (top row in image -> img_y = 0..4, img_x = 4..8).
        assert_eq!(*img.get_pixel(5, 1), WATER_PREVIEW_RGB);
        // Tile (3, 0) is at y = 0 (bottom row in image -> img_y = 8..12, img_x = 12..16).
        assert_eq!(*img.get_pixel(13, 9), HILL_PREVIEW_RGB);
        // Spawn marker at (0, 0) -> img_y = 8..12, img_x = 0..4.
        assert_eq!(*img.get_pixel(1, 9), SPAWN_PREVIEW_RGB);
        // Flat tile at (2, 1) -> img_y = 4..8, img_x = 8..12.
        assert_eq!(*img.get_pixel(9, 5), FLAT_PREVIEW_RGB);
    }
}
