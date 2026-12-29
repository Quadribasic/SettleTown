//! Starter biome partitioning using seeded domain-warped Voronoi cells biased by [`HeightMap`].

#![allow(dead_code)]

use std::collections::VecDeque;

use bevy::prelude::Resource;
use fastnoise_lite::{FastNoiseLite, NoiseType};
use rand::{seq::SliceRandom, Rng};
use serde::{Deserialize, Serialize};

use super::{elevation::HeightMap, world_gen::WorldGenParams};

/// Starter world biomes for `Basic Setup`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Biome {
    /// Lush grassland with wildflowers and deciduous trees.
    #[default]
    Prairie,
    /// Arid rocky dirt and desert scrub.
    Badlands,
    /// Dense woodland with pines and mossy clearings.
    Woodland,
}

/// Grid of [`Biome`] assignments matching the dimensions of [`HeightMap`] and [`ElevationMap`].
#[derive(Debug, Clone, PartialEq, Resource, Serialize, Deserialize)]
pub struct BiomeMap {
    width: usize,
    height: usize,
    tiles: Vec<Biome>,
}

impl BiomeMap {
    /// Partitions the map into `params.clamped_biome_count()` (2–3) starter biomes using
    /// seeded domain-warped Voronoi cells with a gentle [`HeightMap`] elevation bias.
    pub fn generate(height_map: &HeightMap, params: &WorldGenParams) -> Self {
        let width = height_map.width();
        let height = height_map.height();
        let total = width.saturating_mul(height);

        if total == 0 {
            return Self {
                width,
                height,
                tiles: Vec::new(),
            };
        }

        let biome_count = params.clamped_biome_count() as usize;
        let palette: &[Biome] = if biome_count <= 2 {
            &[Biome::Prairie, Biome::Badlands]
        } else {
            &[Biome::Prairie, Biome::Badlands, Biome::Woodland]
        };

        // Place one well-separated Voronoi seed per biome on an angular ring around the map
        // center so every biome claims a large, sweeping macro-region.
        let mut rng = params.create_rng();
        let mut ordered_palette = palette.to_vec();
        ordered_palette.shuffle(&mut rng);

        let cx = width as f32 * 0.5;
        let cy = height as f32 * 0.5;
        let min_dim = width.min(height) as f32;
        let base_angle = rng.gen_range(0.0..std::f32::consts::TAU);
        let angle_step = std::f32::consts::TAU / ordered_palette.len() as f32;

        let mut sites: Vec<(f32, f32, Biome)> = Vec::with_capacity(ordered_palette.len());
        for (i, biome) in ordered_palette.into_iter().enumerate() {
            let angle_jitter = rng.gen_range(-0.25..0.25);
            let angle = base_angle + angle_step * i as f32 + angle_jitter;
            let radius = min_dim * rng.gen_range(0.24..0.34);
            let sx = (cx + angle.cos() * radius).clamp(0.0, width as f32 - 1.0);
            let sy = (cy + angle.sin() * radius).clamp(0.0, height as f32 - 1.0);
            sites.push((sx, sy, biome));
        }

        // Low-frequency domain warp so biome boundaries curve naturally instead of forming straight lines.
        let warp_seed = params.seed.wrapping_add(0xA24B_AED4_963E_E407);
        let folded_seed = ((warp_seed ^ (warp_seed >> 32)) as u32) as i32;
        let mut warp_x = FastNoiseLite::with_seed(folded_seed);
        warp_x.set_noise_type(Some(NoiseType::OpenSimplex2));
        warp_x.set_frequency(Some(0.012));

        let mut warp_y = FastNoiseLite::with_seed(folded_seed.wrapping_add(1));
        warp_y.set_noise_type(Some(NoiseType::OpenSimplex2));
        warp_y.set_frequency(Some(0.012));

        let warp_amp = min_dim * 0.12;
        let mut tiles = Vec::with_capacity(total);

        for y in 0..height {
            for x in 0..width {
                let wx = x as f32 + warp_x.get_noise_2d(x as f32, y as f32) * warp_amp;
                let wy = y as f32 + warp_y.get_noise_2d(x as f32, y as f32) * warp_amp;
                let h = height_map.get(x, y).unwrap_or(0.5);

                let mut best_score = f32::INFINITY;
                let mut best_biome = palette[0];

                for &(sx, sy, biome) in &sites {
                    let dx = wx - sx;
                    let dy = wy - sy;
                    let dist = (dx * dx + dy * dy).sqrt();
                    // Very gentle height bias so elevation nudges boundaries without creating isolated islands.
                    let height_bias = match biome {
                        Biome::Badlands => (1.0 - h) * 3.0,
                        Biome::Prairie => h * 2.0,
                        Biome::Woodland => (h - 0.5).abs() * 2.5,
                    };
                    let score = dist + height_bias;
                    if score < best_score {
                        best_score = score;
                        best_biome = biome;
                    }
                }

                tiles.push(best_biome);
            }
        }

        let mut map = Self {
            width,
            height,
            tiles,
        };
        map.smooth_boundaries();
        let min_region_tiles = total.div_ceil(10).max(1);
        map.absorb_small_components(min_region_tiles);
        map
    }

    /// Absorbs any 4-connected biome region smaller than `min_region_tiles` into its
    /// most frequent neighboring biome so small isolated patches cannot occur.
    fn absorb_small_components(&mut self, min_region_tiles: usize) {
        let total = self.width * self.height;
        if total == 0 || min_region_tiles <= 1 {
            return;
        }

        loop {
            let mut visited = vec![false; total];
            let mut changed = false;

            for start in 0..total {
                if visited[start] {
                    continue;
                }
                let biome = self.tiles[start];
                let mut queue = VecDeque::new();
                let mut component = Vec::new();
                let mut neighbor_counts = [0_usize; 3];

                visited[start] = true;
                queue.push_back(start);

                while let Some(idx) = queue.pop_front() {
                    component.push(idx);
                    let x = idx % self.width;
                    let y = idx / self.width;
                    let neighbors = [
                        x.checked_sub(1).map(|nx| y * self.width + nx),
                        (x + 1 < self.width).then_some(y * self.width + x + 1),
                        y.checked_sub(1).map(|ny| ny * self.width + x),
                        (y + 1 < self.height).then_some((y + 1) * self.width + x),
                    ];

                    for n_idx in neighbors.into_iter().flatten() {
                        let nb = self.tiles[n_idx];
                        if nb == biome {
                            if !visited[n_idx] {
                                visited[n_idx] = true;
                                queue.push_back(n_idx);
                            }
                        } else {
                            match nb {
                                Biome::Prairie => neighbor_counts[0] += 1,
                                Biome::Badlands => neighbor_counts[1] += 1,
                                Biome::Woodland => neighbor_counts[2] += 1,
                            }
                        }
                    }
                }

                if component.len() < min_region_tiles && neighbor_counts.iter().any(|&c| c > 0) {
                    let replacement = if neighbor_counts[0] >= neighbor_counts[1]
                        && neighbor_counts[0] >= neighbor_counts[2]
                    {
                        Biome::Prairie
                    } else if neighbor_counts[1] >= neighbor_counts[2] {
                        Biome::Badlands
                    } else {
                        Biome::Woodland
                    };
                    for idx in component {
                        self.tiles[idx] = replacement;
                    }
                    changed = true;
                }
            }

            if !changed {
                break;
            }
        }
    }

    /// Runs a cellular smoothing pass to eliminate single-tile biome peninsulas and pinholes.
    fn smooth_boundaries(&mut self) {
        if self.width < 3 || self.height < 3 {
            return;
        }
        let mut next = self.tiles.clone();
        for y in 0..self.height {
            for x in 0..self.width {
                let idx = y * self.width + x;
                let current = self.tiles[idx];
                let mut same_cardinals = 0_u8;
                let mut neighbor_counts = [0_u8; 3];

                let neighbors = [
                    x.checked_sub(1).map(|nx| (nx, y)),
                    (x + 1 < self.width).then_some((x + 1, y)),
                    y.checked_sub(1).map(|ny| (x, ny)),
                    (y + 1 < self.height).then_some((x, y + 1)),
                ];

                let mut total_neighbors = 0_u8;
                for (nx, ny) in neighbors.into_iter().flatten() {
                    total_neighbors += 1;
                    let nb = self.tiles[ny * self.width + nx];
                    if nb == current {
                        same_cardinals += 1;
                    }
                    match nb {
                        Biome::Prairie => neighbor_counts[0] += 1,
                        Biome::Badlands => neighbor_counts[1] += 1,
                        Biome::Woodland => neighbor_counts[2] += 1,
                    }
                }

                if total_neighbors >= 3 && same_cardinals <= 1 {
                    let best = if neighbor_counts[0] >= neighbor_counts[1]
                        && neighbor_counts[0] >= neighbor_counts[2]
                    {
                        Biome::Prairie
                    } else if neighbor_counts[1] >= neighbor_counts[2] {
                        Biome::Badlands
                    } else {
                        Biome::Woodland
                    };
                    next[idx] = best;
                }
            }
        }
        self.tiles = next;
    }

    /// Returns the map width in tiles.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Returns the map height in tiles.
    pub fn height(&self) -> usize {
        self.height
    }

    /// Returns the [`Biome`] at `(x, y)`, or `None` if out of bounds.
    pub fn get(&self, x: usize, y: usize) -> Option<Biome> {
        if x < self.width && y < self.height {
            Some(self.tiles[y * self.width + x])
        } else {
            None
        }
    }

    /// Returns a read-only slice of all biome tiles in row-major `(y * width + x)` order.
    pub fn tiles(&self) -> &[Biome] {
        &self.tiles
    }

    /// Counts how many tiles belong to `biome`.
    pub fn count(&self, biome: Biome) -> usize {
        self.tiles.iter().filter(|&&b| b == biome).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resources::world_gen::WorldSize;

    #[test]
    fn biome_map_is_deterministic_and_respects_biome_count() {
        let params_2 = WorldGenParams {
            seed: 12345,
            world_size: WorldSize::Small,
            biome_count: 2,
            ..Default::default()
        };
        let hm = HeightMap::generate(&params_2);
        let bm_a = BiomeMap::generate(&hm, &params_2);
        let bm_b = BiomeMap::generate(&hm, &params_2);

        assert_eq!(bm_a, bm_b);
        assert!(bm_a.count(Biome::Prairie) > 0);
        assert!(bm_a.count(Biome::Badlands) > 0);
        assert_eq!(bm_a.count(Biome::Woodland), 0);

        let params_3 = WorldGenParams {
            biome_count: 3,
            ..params_2
        };
        let bm_3 = BiomeMap::generate(&hm, &params_3);
        assert!(bm_3.count(Biome::Prairie) > 0);
        assert!(bm_3.count(Biome::Badlands) > 0);
        assert!(bm_3.count(Biome::Woodland) > 0);
    }

    #[test]
    fn biome_regions_cover_at_least_ten_percent_of_map() {
        for seed in [0, 1, 42, 12345, 999_999] {
            for biome_count in [2, 3] {
                let params = WorldGenParams {
                    seed,
                    world_size: WorldSize::Small,
                    biome_count,
                    ..Default::default()
                };
                let hm = HeightMap::generate(&params);
                let bm = BiomeMap::generate(&hm, &params);
                let total = bm.width() * bm.height();
                let min_area = total / 10;

                assert!(bm.count(Biome::Prairie) >= min_area);
                assert!(bm.count(Biome::Badlands) >= min_area);
                if biome_count == 3 {
                    assert!(bm.count(Biome::Woodland) >= min_area);
                }

                // Every 4-connected biome region must also be at least 10% of the map.
                let mut visited = vec![false; total];
                for start in 0..total {
                    if visited[start] {
                        continue;
                    }
                    let target = bm.tiles()[start];
                    let mut queue = VecDeque::new();
                    let mut size = 0_usize;
                    visited[start] = true;
                    queue.push_back(start);

                    while let Some(idx) = queue.pop_front() {
                        size += 1;
                        let x = idx % bm.width();
                        let y = idx / bm.width();
                        let neighbors = [
                            x.checked_sub(1).map(|nx| y * bm.width() + nx),
                            (x + 1 < bm.width()).then_some(y * bm.width() + x + 1),
                            y.checked_sub(1).map(|ny| ny * bm.width() + x),
                            (y + 1 < bm.height()).then_some((y + 1) * bm.width() + x),
                        ];
                        for n_idx in neighbors.into_iter().flatten() {
                            if !visited[n_idx] && bm.tiles()[n_idx] == target {
                                visited[n_idx] = true;
                                queue.push_back(n_idx);
                            }
                        }
                    }

                    assert!(
                        size >= min_area,
                        "seed={seed}, biome_count={biome_count}: found small {target:?} region of {size} tiles (< {min_area})"
                    );
                }
            }
        }
    }
}
