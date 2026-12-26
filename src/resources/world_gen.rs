use bevy::prelude::Resource;
use rand::{rngs::StdRng, SeedableRng};
use serde::{Deserialize, Serialize};

/// Preset or custom tile dimensions for procedural world generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WorldSize {
    Small,
    #[default]
    Medium,
    Large,
    Custom {
        width: usize,
        height: usize,
    },
}

impl WorldSize {
    /// Returns `(width, height)` in tiles. Custom sizes are clamped to at least `16x16`.
    #[allow(dead_code)]
    pub fn dimensions(self) -> (usize, usize) {
        match self {
            Self::Small => (160, 160),
            Self::Medium => (320, 320),
            Self::Large => (480, 480),
            Self::Custom { width, height } => (width.max(16), height.max(16)),
        }
    }
}

/// Parameters controlling deterministic procedural world generation.
#[derive(Debug, Clone, PartialEq, Resource, Serialize, Deserialize)]
pub struct WorldGenParams {
    pub seed: u64,
    pub world_size: WorldSize,
    pub biome_count: u8,
    pub water_density: f32,
    pub forest_density: f32,
}

impl Default for WorldGenParams {
    fn default() -> Self {
        Self {
            seed: 0x5E77_1E00_1849_601D, // SETT_LE00_1849_GOLD
            world_size: WorldSize::Medium,
            biome_count: 3,
            water_density: 0.15,
            forest_density: 0.35,
        }
    }
}

impl WorldGenParams {
    /// Returns `(width, height)` in tiles, derived from `world_size`.
    #[allow(dead_code)]
    pub fn dimensions(&self) -> (usize, usize) {
        self.world_size.dimensions()
    }

    /// Clamps `biome_count` to the supported 2–3 starter biome range.
    #[allow(dead_code)]
    pub fn clamped_biome_count(&self) -> u8 {
        self.biome_count.clamp(2, 3)
    }

    /// Clamps `water_density` to `[0.0, 1.0]`.
    #[allow(dead_code)]
    pub fn clamped_water_density(&self) -> f32 {
        self.water_density.clamp(0.0, 1.0)
    }

    /// Clamps `forest_density` to `[0.0, 1.0]`.
    #[allow(dead_code)]
    pub fn clamped_forest_density(&self) -> f32 {
        self.forest_density.clamp(0.0, 1.0)
    }

    /// Creates a deterministic RNG seeded from `self.seed`.
    #[allow(dead_code)]
    pub fn create_rng(&self) -> StdRng {
        StdRng::seed_from_u64(self.seed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::Rng;

    #[test]
    fn world_size_returns_expected_dimensions() {
        assert_eq!(WorldSize::Small.dimensions(), (160, 160));
        assert_eq!(WorldSize::Medium.dimensions(), (320, 320));
        assert_eq!(WorldSize::Large.dimensions(), (480, 480));
        assert_eq!(
            WorldSize::Custom {
                width: 64,
                height: 96
            }
            .dimensions(),
            (64, 96)
        );
        assert_eq!(
            WorldSize::Custom {
                width: 4,
                height: 8
            }
            .dimensions(),
            (16, 16)
        );
    }

    #[test]
    fn world_gen_params_clamps_ranges_and_produces_deterministic_rng() {
        let params = WorldGenParams {
            seed: 42,
            world_size: WorldSize::Small,
            biome_count: 99,
            water_density: 1.5,
            forest_density: -0.25,
        };

        assert_eq!(params.dimensions(), (160, 160));
        assert_eq!(params.clamped_biome_count(), 3);
        assert_eq!(params.clamped_water_density(), 1.0);
        assert_eq!(params.clamped_forest_density(), 0.0);

        let mut rng_a = params.create_rng();
        let mut rng_b = params.create_rng();
        let seq_a: Vec<u64> = (0..8).map(|_| rng_a.gen()).collect();
        let seq_b: Vec<u64> = (0..8).map(|_| rng_b.gen()).collect();
        assert_eq!(seq_a, seq_b);
    }

    #[test]
    fn world_gen_params_roundtrips_json() {
        let params = WorldGenParams {
            seed: 123456789,
            world_size: WorldSize::Large,
            biome_count: 2,
            water_density: 0.2,
            forest_density: 0.6,
        };
        let json = serde_json::to_string(&params).expect("serialize");
        let decoded: WorldGenParams = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(params, decoded);
    }
}
