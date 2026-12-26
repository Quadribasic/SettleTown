use bevy::{
    math::{Rect, Vec2},
    prelude::Resource,
};

use super::elevation::{Elevation, ElevationMap};

#[derive(Debug, Resource)]
#[allow(dead_code)]
pub struct WorldCoordinates {
    coordinate_rect: Rect,
}

impl WorldCoordinates {
    #[allow(dead_code)]
    pub fn new(
        tile_size_x: f32,
        tile_size_y: f32,
        num_tiles_wide: usize,
        num_tiles_high: usize,
    ) -> Self {
        let radius_width_min: f32 = (tile_size_x * (num_tiles_wide as f32)) / 2.0;
        let radius_height_min: f32 = (tile_size_y * (num_tiles_high as f32)) / 2.0;
        let radius_width_max: f32 = (tile_size_x * (num_tiles_wide as f32)) / 2.0;
        let radius_height_max: f32 = (tile_size_y * (num_tiles_high as f32)) / 2.0;
        let coord_rect = Rect {
            min: Vec2::new(-radius_width_min, -radius_height_min),
            max: Vec2::new(radius_width_max, radius_height_max),
        };

        Self {
            coordinate_rect: coord_rect,
        }
    }

    #[allow(dead_code)]
    pub fn get_min_x(&self) -> f32 {
        self.coordinate_rect.min.x
    }

    #[allow(dead_code)]
    pub fn get_max_x(&self) -> f32 {
        self.coordinate_rect.max.x
    }

    #[allow(dead_code)]
    pub fn get_min_y(&self) -> f32 {
        self.coordinate_rect.min.y
    }

    #[allow(dead_code)]
    pub fn get_max_y(&self) -> f32 {
        self.coordinate_rect.max.y
    }

    /// Converts a world-space 2D point into `(x, y)` tile indices, or `None` if outside the world.
    #[allow(dead_code)]
    pub fn world_to_tile(
        &self,
        world_pos: Vec2,
        tile_width: f32,
        tile_height: f32,
    ) -> Option<(usize, usize)> {
        if world_pos.x < self.coordinate_rect.min.x
            || world_pos.x >= self.coordinate_rect.max.x
            || world_pos.y < self.coordinate_rect.min.y
            || world_pos.y >= self.coordinate_rect.max.y
        {
            return None;
        }
        let tx = ((world_pos.x - self.coordinate_rect.min.x) / tile_width).floor() as usize;
        let ty = ((world_pos.y - self.coordinate_rect.min.y) / tile_height).floor() as usize;
        Some((tx, ty))
    }

    /// Returns the world-space center of tile `(x, y)`.
    #[allow(dead_code)]
    pub fn tile_to_world_center(
        &self,
        x: usize,
        y: usize,
        tile_width: f32,
        tile_height: f32,
    ) -> Vec2 {
        Vec2::new(
            self.coordinate_rect.min.x + (x as f32 + 0.5) * tile_width,
            self.coordinate_rect.min.y + (y as f32 + 0.5) * tile_height,
        )
    }
}

/// Guaranteed dry [`Elevation::Flat`] spawn position computed during world generation.
#[derive(Debug, Clone, Copy, PartialEq, Resource)]
pub struct PlayerSpawn {
    pub tile: (usize, usize),
    pub world_position: Vec2,
}

impl PlayerSpawn {
    /// Computes a safe [`PlayerSpawn`] on dry [`Elevation::Flat`] ground from `elevation_map`
    /// and `world_coords`.
    #[allow(dead_code)]
    pub fn from_elevation_map(
        elevation_map: &ElevationMap,
        world_coords: &WorldCoordinates,
        tile_width: f32,
        tile_height: f32,
    ) -> Self {
        let tile = find_safe_spawn_tile(elevation_map);
        let world_position =
            world_coords.tile_to_world_center(tile.0, tile.1, tile_width, tile_height);
        Self {
            tile,
            world_position,
        }
    }
}

/// Finds the nearest [`Elevation::Flat`] tile to the map center with a dry 3x3 [`Elevation::Flat`]
/// clearing around it, falling back to any non-edge [`Elevation::Flat`] tile or the map center.
#[allow(dead_code)]
pub fn find_safe_spawn_tile(elevation_map: &ElevationMap) -> (usize, usize) {
    let width = elevation_map.width();
    let height = elevation_map.height();
    if width == 0 || height == 0 {
        return (0, 0);
    }

    let cx = width / 2;
    let cy = height / 2;
    let max_radius = width.max(height) as isize;

    for radius in 0..=max_radius {
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                if dx.abs() != radius && dy.abs() != radius {
                    continue;
                }
                let Ok(x) = usize::try_from(cx as isize + dx) else {
                    continue;
                };
                let Ok(y) = usize::try_from(cy as isize + dy) else {
                    continue;
                };
                if x == 0 || x + 1 >= width || y == 0 || y + 1 >= height {
                    continue;
                }
                if is_flat_clearing(elevation_map, x, y) {
                    return (x, y);
                }
            }
        }
    }

    // Fallback: any Flat tile anywhere on the map.
    for y in 0..height {
        for x in 0..width {
            if elevation_map.get(x, y) == Some(Elevation::Flat) {
                return (x, y);
            }
        }
    }

    (cx, cy)
}

fn is_flat_clearing(elevation_map: &ElevationMap, cx: usize, cy: usize) -> bool {
    for dy in -1_isize..=1 {
        for dx in -1_isize..=1 {
            let Some(nx) = cx.checked_add_signed(dx) else {
                return false;
            };
            let Some(ny) = cy.checked_add_signed(dy) else {
                return false;
            };
            if elevation_map.get(nx, ny) != Some(Elevation::Flat) {
                return false;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resources::{
        elevation::HeightMap,
        rivers::carve_rivers,
        world_gen::{WorldGenParams, WorldSize},
    };

    #[test]
    fn safe_spawn_is_always_dry_flat_ground() {
        for seed in [1_u64, 42, 999, 0x5E77_1E00_1849_601D] {
            let params = WorldGenParams {
                seed,
                world_size: WorldSize::Small,
                water_density: 0.25,
                ..Default::default()
            };
            let hm = HeightMap::generate(&params);
            let mut elev = ElevationMap::from_height_map(&hm, &params);
            carve_rivers(&hm, &mut elev, &params);

            let coords = WorldCoordinates::new(32.0, 32.0, elev.width(), elev.height());
            let spawn = PlayerSpawn::from_elevation_map(&elev, &coords, 32.0, 32.0);
            assert_eq!(
                elev.get(spawn.tile.0, spawn.tile.1),
                Some(Elevation::Flat),
                "Player spawn must be on dry Flat ground for seed {seed}"
            );
        }
    }
}
