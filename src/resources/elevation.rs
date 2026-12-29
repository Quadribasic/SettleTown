//! Continuous heightmap generation, quantile thresholding, and discrete elevation grid.

#![allow(dead_code)]

use std::collections::VecDeque;

use bevy::prelude::Resource;
use fastnoise_lite::{FastNoiseLite, FractalType, NoiseType};
use serde::{Deserialize, Serialize};

use super::world_gen::WorldGenParams;

/// Default number of FBM octaves used when generating a world heightmap.
pub const DEFAULT_FBM_OCTAVES: i32 = 3;

/// Default noise frequency tuned for macro-scale terrain features (1–2 major basins and broad hills).
pub const DEFAULT_HEIGHTMAP_FREQUENCY: f32 = 0.007;

/// Default upper-quantile fraction of terrain classified as [`Elevation::Hill`].
pub const DEFAULT_HILL_DENSITY: f32 = 0.15;

/// Minimum connected tile count for a water body to survive shoreline cleanup.
pub const MIN_LAKE_TILE_COUNT: usize = 12;

/// Discrete terrain elevation band derived from a continuous [`HeightMap`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Elevation {
    /// Submerged lake or river basin tile.
    Water,
    /// Walkable level ground.
    #[default]
    Flat,
    /// Elevated terrain that expands line of sight.
    Hill,
}

/// Continuous `[0.0, 1.0]` heightmap retained for elevation thresholding, river carving,
/// biome placement, and prop spawning.
#[derive(Debug, Clone, PartialEq, Resource, Serialize, Deserialize)]
pub struct HeightMap {
    width: usize,
    height: usize,
    values: Vec<f32>,
}

impl HeightMap {
    /// Generates a deterministic, normalized `[0.0, 1.0]` heightmap from `params` using
    /// 3-octave seeded FBM noise.
    pub fn generate(params: &WorldGenParams) -> Self {
        let (width, height) = params.dimensions();
        Self::generate_with_config(
            width,
            height,
            params.seed,
            DEFAULT_FBM_OCTAVES,
            DEFAULT_HEIGHTMAP_FREQUENCY,
        )
    }

    /// Generates a deterministic, normalized `[0.0, 1.0]` heightmap for explicit dimensions,
    /// seed, FBM octave count, and base frequency.
    pub fn generate_with_config(
        width: usize,
        height: usize,
        seed: u64,
        octaves: i32,
        frequency: f32,
    ) -> Self {
        let total = width.saturating_mul(height);
        if total == 0 {
            return Self {
                width,
                height,
                values: Vec::new(),
            };
        }

        // Fold the 64-bit world seed into fastnoise-lite's 32-bit signed seed.
        let folded_seed = ((seed ^ (seed >> 32)) as u32) as i32;

        let mut noise = FastNoiseLite::with_seed(folded_seed);
        noise.set_noise_type(Some(NoiseType::OpenSimplex2));
        noise.set_fractal_type(Some(FractalType::FBm));
        noise.set_fractal_octaves(Some(octaves.clamp(2, 3)));
        noise.set_frequency(Some(frequency));

        let mut values = Vec::with_capacity(total);
        let mut min_val = f32::INFINITY;
        let mut max_val = f32::NEG_INFINITY;

        for y in 0..height {
            for x in 0..width {
                let sample = noise.get_noise_2d(x as f32, y as f32);
                min_val = min_val.min(sample);
                max_val = max_val.max(sample);
                values.push(sample);
            }
        }

        let range = max_val - min_val;
        if range <= f32::EPSILON {
            values.fill(0.5);
        } else {
            for v in &mut values {
                *v = ((*v - min_val) / range).clamp(0.0, 1.0);
            }
        }

        Self {
            width,
            height,
            values,
        }
    }

    /// Creates a [`HeightMap`] from pre-computed values, normalizing them into `[0.0, 1.0]`.
    #[allow(dead_code)]
    pub fn from_raw(width: usize, height: usize, mut values: Vec<f32>) -> Self {
        assert_eq!(
            values.len(),
            width.saturating_mul(height),
            "HeightMap buffer length must equal width * height"
        );
        if values.is_empty() {
            return Self {
                width,
                height,
                values,
            };
        }

        let min_val = values.iter().copied().fold(f32::INFINITY, f32::min);
        let max_val = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let range = max_val - min_val;

        if range <= f32::EPSILON {
            values.fill(0.5);
        } else {
            for v in &mut values {
                *v = ((*v - min_val) / range).clamp(0.0, 1.0);
            }
        }

        Self {
            width,
            height,
            values,
        }
    }

    /// Returns the map width in tiles.
    #[allow(dead_code)]
    pub fn width(&self) -> usize {
        self.width
    }

    /// Returns the map height in tiles.
    #[allow(dead_code)]
    pub fn height(&self) -> usize {
        self.height
    }

    /// Returns the normalized height `[0.0, 1.0]` at `(x, y)`, or `None` if out of bounds.
    #[allow(dead_code)]
    pub fn get(&self, x: usize, y: usize) -> Option<f32> {
        self.index(x, y).map(|idx| self.values[idx])
    }

    /// Sets the height at `(x, y)` (clamped to `[0.0, 1.0]`), returning `false` if out of bounds.
    #[allow(dead_code)]
    pub fn set(&mut self, x: usize, y: usize, value: f32) -> bool {
        if let Some(idx) = self.index(x, y) {
            self.values[idx] = value.clamp(0.0, 1.0);
            true
        } else {
            false
        }
    }

    /// Returns a read-only slice of all height values in row-major `(y * width + x)` order.
    #[allow(dead_code)]
    pub fn values(&self) -> &[f32] {
        &self.values
    }

    /// Computes the height threshold at the given `fraction` (`[0.0, 1.0]`) quantile.
    ///
    /// Returns `-1.0` when `fraction <= 0.0` and `2.0` when `fraction >= 1.0` so strict
    /// `<= threshold` comparisons select 0% or 100% of tiles respectively.
    pub fn quantile_threshold(&self, fraction: f32) -> f32 {
        let clamped = fraction.clamp(0.0, 1.0);
        if self.values.is_empty() || clamped <= 0.0 {
            return -1.0;
        }
        if clamped >= 1.0 {
            return 2.0;
        }

        let mut sorted = self.values.clone();
        sorted.sort_by(f32::total_cmp);

        let target_count = (sorted.len() as f32 * clamped).round() as usize;
        if target_count == 0 {
            return -1.0;
        }

        let index = (target_count - 1).min(sorted.len() - 1);
        sorted[index]
    }

    fn index(&self, x: usize, y: usize) -> Option<usize> {
        if x < self.width && y < self.height {
            Some(y * self.width + x)
        } else {
            None
        }
    }
}

/// Queryable discrete elevation grid derived from a [`HeightMap`].
#[derive(Debug, Clone, PartialEq, Resource, Serialize, Deserialize)]
pub struct ElevationMap {
    width: usize,
    height: usize,
    tiles: Vec<Elevation>,
}

impl ElevationMap {
    /// Classifies a [`HeightMap`] into [`Elevation::Water`], [`Elevation::Flat`], and
    /// [`Elevation::Hill`] using quantile thresholding driven by `params.clamped_water_density()`,
    /// followed by shoreline cleanup.
    pub fn from_height_map(height_map: &HeightMap, params: &WorldGenParams) -> Self {
        Self::from_height_map_with_densities(
            height_map,
            params.clamped_water_density(),
            DEFAULT_HILL_DENSITY,
            MIN_LAKE_TILE_COUNT,
        )
    }

    /// Classifies a [`HeightMap`] with explicit water density, hill density, and minimum
    /// connected lake size before shoreline puddle removal.
    pub fn from_height_map_with_densities(
        height_map: &HeightMap,
        water_density: f32,
        hill_density: f32,
        min_lake_size: usize,
    ) -> Self {
        let width = height_map.width;
        let height = height_map.height;
        let total = width.saturating_mul(height);

        if total == 0 {
            return Self {
                width,
                height,
                tiles: Vec::new(),
            };
        }

        let water_fraction = water_density.clamp(0.0, 1.0);
        let hill_fraction = hill_density.clamp(0.0, 1.0);

        let water_threshold = height_map.quantile_threshold(water_fraction);
        let hill_threshold = height_map.quantile_threshold(1.0 - hill_fraction);

        let mut tiles = Vec::with_capacity(total);
        for &h in &height_map.values {
            let elevation = if h <= water_threshold {
                Elevation::Water
            } else if hill_fraction > 0.0 && h > hill_threshold {
                Elevation::Hill
            } else {
                Elevation::Flat
            };
            tiles.push(elevation);
        }

        let mut map = Self {
            width,
            height,
            tiles,
        };

        if water_fraction > 0.0 && water_fraction < 1.0 {
            map.smooth_shorelines();
            if min_lake_size > 1 {
                map.remove_small_water_puddles(min_lake_size);
                map.retain_largest_lakes(2);
            }
        }

        if hill_fraction > 0.0 && hill_fraction < 1.0 {
            map.smooth_hills();
            map.resolve_hill_pinches();
        }

        map
    }

    /// Returns the grid width in tiles.
    #[allow(dead_code)]
    pub fn width(&self) -> usize {
        self.width
    }

    /// Returns the grid height in tiles.
    #[allow(dead_code)]
    pub fn height(&self) -> usize {
        self.height
    }

    /// Returns the [`Elevation`] at `(x, y)`, or `None` if out of bounds.
    #[allow(dead_code)]
    pub fn get(&self, x: usize, y: usize) -> Option<Elevation> {
        self.index(x, y).map(|idx| self.tiles[idx])
    }

    /// Sets the [`Elevation`] at `(x, y)`, returning `false` if out of bounds.
    #[allow(dead_code)]
    pub fn set(&mut self, x: usize, y: usize, elevation: Elevation) -> bool {
        if let Some(idx) = self.index(x, y) {
            self.tiles[idx] = elevation;
            true
        } else {
            false
        }
    }

    /// Returns a read-only slice of all elevation tiles in row-major `(y * width + x)` order.
    #[allow(dead_code)]
    pub fn tiles(&self) -> &[Elevation] {
        &self.tiles
    }

    /// Counts how many tiles have the given [`Elevation`].
    #[allow(dead_code)]
    pub fn count(&self, elevation: Elevation) -> usize {
        self.tiles.iter().filter(|&&t| t == elevation).count()
    }

    /// Returns the fraction `[0.0, 1.0]` of tiles with the given [`Elevation`].
    #[allow(dead_code)]
    pub fn fraction(&self, elevation: Elevation) -> f32 {
        if self.tiles.is_empty() {
            0.0
        } else {
            self.count(elevation) as f32 / self.tiles.len() as f32
        }
    }

    fn index(&self, x: usize, y: usize) -> Option<usize> {
        if x < self.width && y < self.height {
            Some(y * self.width + x)
        } else {
            None
        }
    }

    /// Performs a single cellular smoothing pass to round off single-tile shoreline spikes
    /// and fill isolated 1-tile land pinholes inside lakes.
    fn smooth_shorelines(&mut self) {
        let mut next = self.tiles.clone();

        for y in 0..self.height {
            for x in 0..self.width {
                let idx = y * self.width + x;
                let water_neighbors = self.count_cardinal_water_neighbors(x, y);

                match self.tiles[idx] {
                    Elevation::Water if water_neighbors <= 1 => {
                        next[idx] = Elevation::Flat;
                    }
                    Elevation::Flat if water_neighbors >= 4 => {
                        next[idx] = Elevation::Water;
                    }
                    _ => {}
                }
            }
        }

        self.tiles = next;
    }

    /// Widens diagonal water pinches (`NW`+`SE` or `NE`+`SW` land corners around a single
    /// water tile) by 1 tile so 3x6 shoreline tilesets never have to draw two opposite corners.
    pub fn resolve_water_pinches(&mut self) {
        if self.width < 3 || self.height < 3 {
            return;
        }
        let mut additions = Vec::new();
        for y in 1..(self.height - 1) {
            for x in 1..(self.width - 1) {
                if self.get(x, y) != Some(Elevation::Water) {
                    continue;
                }
                let n = self.get(x, y + 1) == Some(Elevation::Water);
                let s = self.get(x, y - 1) == Some(Elevation::Water);
                let w = self.get(x - 1, y) == Some(Elevation::Water);
                let e = self.get(x + 1, y) == Some(Elevation::Water);
                if !(n && s && w && e) {
                    continue;
                }
                let nw = self.get(x - 1, y + 1) == Some(Elevation::Water);
                let ne = self.get(x + 1, y + 1) == Some(Elevation::Water);
                let sw = self.get(x - 1, y - 1) == Some(Elevation::Water);
                let se = self.get(x + 1, y - 1) == Some(Elevation::Water);

                if !nw && !se {
                    additions.push((x - 1, y + 1));
                }
                if !ne && !sw {
                    additions.push((x + 1, y + 1));
                }
            }
        }
        for (ax, ay) in additions {
            self.set(ax, ay, Elevation::Water);
        }
    }

    /// Smooths hill plateaus so there are no 1-tile-wide hill spikes or isolated pinholes.
    pub fn smooth_hills(&mut self) {
        if self.width < 3 || self.height < 3 {
            return;
        }
        for _ in 0..3 {
            let mut next = self.tiles.clone();
            let mut changed = false;
            for y in 0..self.height {
                for x in 0..self.width {
                    let idx = y * self.width + x;
                    let current = self.tiles[idx];
                    if current == Elevation::Water {
                        continue;
                    }

                    let n = y + 1 < self.height
                        && self.tiles[(y + 1) * self.width + x] == Elevation::Hill;
                    let s = y > 0 && self.tiles[(y - 1) * self.width + x] == Elevation::Hill;
                    let w = x > 0 && self.tiles[y * self.width + (x - 1)] == Elevation::Hill;
                    let e = x + 1 < self.width
                        && self.tiles[y * self.width + (x + 1)] == Elevation::Hill;
                    let hill_neighbors = n as u8 + s as u8 + w as u8 + e as u8;

                    if current == Elevation::Hill
                        && ((!n && !s) || (!w && !e) || hill_neighbors <= 1)
                    {
                        next[idx] = Elevation::Flat;
                        changed = true;
                    } else if current == Elevation::Flat && hill_neighbors >= 3 {
                        next[idx] = Elevation::Hill;
                        changed = true;
                    }
                }
            }
            self.tiles = next;
            if !changed {
                break;
            }
        }
    }

    /// Eliminates diagonal `Hill` pinches where two `Hill` tiles touch only at a corner
    /// across `Flat` tiles, ensuring continuous cliff edges.
    pub fn resolve_hill_pinches(&mut self) {
        if self.width < 2 || self.height < 2 {
            return;
        }
        loop {
            let mut changed = false;
            for y in 0..self.height - 1 {
                for x in 0..self.width - 1 {
                    let bl_idx = y * self.width + x;
                    let br_idx = y * self.width + (x + 1);
                    let tl_idx = (y + 1) * self.width + x;
                    let tr_idx = (y + 1) * self.width + (x + 1);

                    let bl = self.tiles[bl_idx] == Elevation::Hill;
                    let br = self.tiles[br_idx] == Elevation::Hill;
                    let tl = self.tiles[tl_idx] == Elevation::Hill;
                    let tr = self.tiles[tr_idx] == Elevation::Hill;

                    if bl && tr && !br && !tl {
                        if self.tiles[tl_idx] == Elevation::Flat {
                            self.tiles[tl_idx] = Elevation::Hill;
                        } else if self.tiles[br_idx] == Elevation::Flat {
                            self.tiles[br_idx] = Elevation::Hill;
                        } else {
                            self.tiles[bl_idx] = Elevation::Flat;
                        }
                        changed = true;
                    } else if br && tl && !bl && !tr {
                        if self.tiles[tr_idx] == Elevation::Flat {
                            self.tiles[tr_idx] = Elevation::Hill;
                        } else if self.tiles[bl_idx] == Elevation::Flat {
                            self.tiles[bl_idx] = Elevation::Hill;
                        } else {
                            self.tiles[br_idx] = Elevation::Flat;
                        }
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
    }

    fn count_cardinal_water_neighbors(&self, x: usize, y: usize) -> u8 {
        let mut count = 0;
        if x > 0 && self.tiles[y * self.width + (x - 1)] == Elevation::Water {
            count += 1;
        }
        if x + 1 < self.width && self.tiles[y * self.width + (x + 1)] == Elevation::Water {
            count += 1;
        }
        if y > 0 && self.tiles[(y - 1) * self.width + x] == Elevation::Water {
            count += 1;
        }
        if y + 1 < self.height && self.tiles[(y + 1) * self.width + x] == Elevation::Water {
            count += 1;
        }
        count
    }

    /// Removes connected [`Elevation::Water`] components smaller than `min_lake_size`
    /// by converting them to [`Elevation::Flat`].
    fn remove_small_water_puddles(&mut self, min_lake_size: usize) {
        let total = self.tiles.len();
        let mut visited = vec![false; total];
        let mut queue = VecDeque::new();
        let mut component = Vec::new();

        for start_y in 0..self.height {
            for start_x in 0..self.width {
                let start_idx = start_y * self.width + start_x;
                if visited[start_idx] || self.tiles[start_idx] != Elevation::Water {
                    continue;
                }

                visited[start_idx] = true;
                queue.push_back((start_x, start_y));
                component.clear();

                while let Some((x, y)) = queue.pop_front() {
                    let idx = y * self.width + x;
                    component.push(idx);

                    let neighbors = [
                        x.checked_sub(1).map(|nx| (nx, y)),
                        (x + 1 < self.width).then_some((x + 1, y)),
                        y.checked_sub(1).map(|ny| (x, ny)),
                        (y + 1 < self.height).then_some((x, y + 1)),
                    ];

                    for (nx, ny) in neighbors.into_iter().flatten() {
                        let nidx = ny * self.width + nx;
                        if !visited[nidx] && self.tiles[nidx] == Elevation::Water {
                            visited[nidx] = true;
                            queue.push_back((nx, ny));
                        }
                    }
                }

                if component.len() < min_lake_size {
                    for &idx in &component {
                        self.tiles[idx] = Elevation::Flat;
                    }
                }
            }
        }
    }

    /// Retains at most `max_lakes` largest connected [`Elevation::Water`] bodies, converting
    /// smaller disconnected basins back to [`Elevation::Flat`].
    fn retain_largest_lakes(&mut self, max_lakes: usize) {
        if max_lakes == 0 {
            return;
        }
        let total = self.tiles.len();
        let mut visited = vec![false; total];
        let mut queue = VecDeque::new();
        let mut components: Vec<Vec<usize>> = Vec::new();

        for start_y in 0..self.height {
            for start_x in 0..self.width {
                let start_idx = start_y * self.width + start_x;
                if visited[start_idx] || self.tiles[start_idx] != Elevation::Water {
                    continue;
                }

                visited[start_idx] = true;
                queue.push_back((start_x, start_y));
                let mut component = Vec::new();

                while let Some((x, y)) = queue.pop_front() {
                    let idx = y * self.width + x;
                    component.push(idx);

                    let neighbors = [
                        x.checked_sub(1).map(|nx| (nx, y)),
                        (x + 1 < self.width).then_some((x + 1, y)),
                        y.checked_sub(1).map(|ny| (x, ny)),
                        (y + 1 < self.height).then_some((x, y + 1)),
                    ];

                    for (nx, ny) in neighbors.into_iter().flatten() {
                        let nidx = ny * self.width + nx;
                        if !visited[nidx] && self.tiles[nidx] == Elevation::Water {
                            visited[nidx] = true;
                            queue.push_back((nx, ny));
                        }
                    }
                }

                components.push(component);
            }
        }

        if components.len() <= max_lakes {
            return;
        }

        components.sort_by_key(|c| std::cmp::Reverse(c.len()));
        for component in components.into_iter().skip(max_lakes) {
            for idx in component {
                self.tiles[idx] = Elevation::Flat;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resources::world_gen::WorldSize;

    #[test]
    fn height_map_is_normalized_deterministic_and_queryable() {
        let params = WorldGenParams {
            seed: 0xDEADBEEF_CAFEBABE,
            world_size: WorldSize::Custom {
                width: 64,
                height: 48,
            },
            ..Default::default()
        };

        let hm_a = HeightMap::generate(&params);
        let hm_b = HeightMap::generate(&params);
        assert_eq!(hm_a, hm_b);
        assert_eq!(hm_a.width(), 64);
        assert_eq!(hm_a.height(), 48);
        assert_eq!(hm_a.values().len(), 64 * 48);

        let min = hm_a.values().iter().copied().fold(f32::INFINITY, f32::min);
        let max = hm_a
            .values()
            .iter()
            .copied()
            .fold(f32::NEG_INFINITY, f32::max);
        assert!((0.0..=1.0).contains(&min));
        assert!((0.0..=1.0).contains(&max));
        assert!((max - min) > 0.5);

        assert!(hm_a.get(0, 0).is_some());
        assert!(hm_a.get(63, 47).is_some());
        assert!(hm_a.get(64, 47).is_none());
        assert!(hm_a.get(63, 48).is_none());

        let other_params = WorldGenParams { seed: 99, ..params };
        let hm_c = HeightMap::generate(&other_params);
        assert_ne!(hm_a.values(), hm_c.values());
    }

    #[test]
    fn lake_coverage_scales_reliably_with_water_density_across_seeds() {
        for seed in [1_u64, 42, 0x5E77_1E00_1849_601D] {
            let low_params = WorldGenParams {
                seed,
                world_size: WorldSize::Small,
                water_density: 0.10,
                ..Default::default()
            };
            let mid_params = WorldGenParams {
                water_density: 0.25,
                ..low_params.clone()
            };
            let high_params = WorldGenParams {
                water_density: 0.45,
                ..low_params.clone()
            };

            let hm = HeightMap::generate(&low_params);
            let low_water =
                ElevationMap::from_height_map(&hm, &low_params).fraction(Elevation::Water);
            let mid_water =
                ElevationMap::from_height_map(&hm, &mid_params).fraction(Elevation::Water);
            let high_water =
                ElevationMap::from_height_map(&hm, &high_params).fraction(Elevation::Water);

            assert!(
                low_water < mid_water && mid_water < high_water,
                "Expected monotonic water scaling for seed {seed}: {low_water} < {mid_water} < {high_water}"
            );
            assert!(
                (low_water - 0.10).abs() < 0.06,
                "Expected ~10% water for seed {seed}, got {low_water}"
            );
            assert!(
                (mid_water - 0.25).abs() < 0.06,
                "Expected ~25% water for seed {seed}, got {mid_water}"
            );
            assert!(
                (high_water - 0.45).abs() < 0.08,
                "Expected ~45% water for seed {seed}, got {high_water}"
            );
        }
    }

    #[test]
    fn zero_and_full_water_density_handle_extremes_cleanly() {
        let params = WorldGenParams {
            seed: 7,
            world_size: WorldSize::Custom {
                width: 32,
                height: 32,
            },
            water_density: 0.0,
            ..Default::default()
        };
        let hm = HeightMap::generate(&params);

        let dry = ElevationMap::from_height_map(&hm, &params);
        assert_eq!(dry.count(Elevation::Water), 0);
        assert!(dry.count(Elevation::Hill) > 0);
        assert!(dry.count(Elevation::Flat) > 0);

        let flooded_params = WorldGenParams {
            water_density: 1.0,
            ..params
        };
        let flooded = ElevationMap::from_height_map(&hm, &flooded_params);
        assert_eq!(flooded.count(Elevation::Water), 32 * 32);
        assert_eq!(flooded.count(Elevation::Flat), 0);
        assert_eq!(flooded.count(Elevation::Hill), 0);
    }

    #[test]
    fn shoreline_cleanup_removes_tiny_isolated_water_puddles_but_keeps_lakes() {
        // 16x16 grid: one 2-tile puddle in top-left, one 4x4 (16-tile) lake in bottom-right.
        let width = 16;
        let height = 16;
        let mut raw = vec![0.5_f32; width * height];

        // 2-tile puddle at (1, 1) and (2, 1) (well below MIN_LAKE_TILE_COUNT = 12)
        raw[width + 1] = 0.0;
        raw[width + 2] = 0.0;

        // 4x4 = 16-tile lake (survives smoothing and >= 12 threshold)
        for y in 10..14 {
            for x in 10..14 {
                raw[y * width + x] = 0.0;
            }
        }

        // Total low tiles = 18 / 256 = 0.0703125
        let hm = HeightMap::from_raw(width, height, raw);
        let elev = ElevationMap::from_height_map_with_densities(
            &hm,
            18.0 / 256.0,
            0.0,
            MIN_LAKE_TILE_COUNT,
        );

        assert_eq!(elev.get(1, 1), Some(Elevation::Flat));
        assert_eq!(elev.get(2, 1), Some(Elevation::Flat));
        assert_eq!(elev.get(11, 11), Some(Elevation::Water));
        assert_eq!(elev.count(Elevation::Water), 16);
    }
}
