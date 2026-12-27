//! Starter biome partitioning using seeded domain-warped Voronoi cells biased by [`HeightMap`].

#![allow(dead_code)]

use bevy::prelude::Resource;
use fastnoise_lite::{FastNoiseLite, NoiseType};
use rand::Rng;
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

        // Place 2–3 Voronoi seeds per biome so regions wrap organically across the map.
        let mut rng = params.create_rng();
        let sites_per_biome = 2;
        let mut sites: Vec<(f32, f32, Biome)> =
            Vec::with_capacity(palette.len() * sites_per_biome);
        for &biome in palette {
            for _ in 0..sites_per_biome {
                let sx = rng.gen_range(0.0..width as f32);
                let sy = rng.gen_range(0.0..height as f32);
                sites.push((sx, sy, biome));
            }
        }

        // Low-frequency domain warp so biome boundaries curve naturally instead of forming straight lines.
        let warp_seed = params.seed.wrapping_add(0xA24B_AED4_963E_E407);
        let folded_seed = ((warp_seed ^ (warp_seed >> 32)) as u32) as i32;
        let mut warp_x = FastNoiseLite::with_seed(folded_seed);
        warp_x.set_noise_type(Some(NoiseType::OpenSimplex2));
        warp_x.set_frequency(Some(0.015));

        let mut warp_y = FastNoiseLite::with_seed(folded_seed.wrapping_add(1));
        warp_y.set_noise_type(Some(NoiseType::OpenSimplex2));
        warp_y.set_frequency(Some(0.015));

        let warp_amp = (width.min(height) as f32) * 0.12;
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
                    // Gentle height bias: high ground slightly favors Badlands, mid/low favors Prairie/Woodland.
                    let height_bias = match biome {
                        Biome::Badlands => (1.0 - h) * 18.0,
                        Biome::Prairie => h * 12.0,
                        Biome::Woodland => (h - 0.5).abs() * 14.0,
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
        map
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
}
