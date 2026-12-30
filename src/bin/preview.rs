//! CLI utility to render a procedural world's terrain, hills, optional lakes/rivers,
//! and safe player spawn into a PNG preview image.

use std::path::PathBuf;

use clap::{Parser, ValueEnum};

use settle_town::resources::{
    elevation::{ElevationMap, HeightMap},
    rivers::{carve_rivers, render_elevation_preview_png, DEFAULT_PREVIEW_TILE_PIXELS},
    world::find_safe_spawn_tile,
    world_gen::{WorldGenParams, WorldSize},
};

#[derive(Debug, Clone, Copy, ValueEnum)]
enum SizePreset {
    Small,
    Medium,
    Large,
}

impl From<SizePreset> for WorldSize {
    fn from(preset: SizePreset) -> Self {
        match preset {
            SizePreset::Small => Self::Small,
            SizePreset::Medium => Self::Medium,
            SizePreset::Large => Self::Large,
        }
    }
}

/// Command-line arguments for the terrain preview utility.
#[derive(Parser, Debug)]
#[command(
    name = "preview",
    author,
    version,
    about = "Render a PNG preview of generated terrain, hills, optional lakes/rivers, and spawn tile"
)]
struct Args {
    /// World generation seed (uses the built-in default seed when omitted).
    #[arg(long)]
    seed: Option<u64>,

    /// World size preset.
    #[arg(long, value_enum, default_value_t = SizePreset::Medium)]
    size: SizePreset,

    /// Include lakes and A* carved rivers in the preview.
    #[arg(long)]
    water: bool,

    /// Target water density in [0.0, 1.0] (used when --water is enabled).
    #[arg(long)]
    water_density: Option<f32>,

    /// Pixels per tile in the output PNG.
    #[arg(long, default_value_t = DEFAULT_PREVIEW_TILE_PIXELS)]
    tile_pixels: u32,

    /// Output PNG path.
    #[arg(long, default_value = "log/preview.png")]
    output: PathBuf,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let defaults = WorldGenParams::default();

    let water_density = if args.water {
        args.water_density.unwrap_or(defaults.water_density)
    } else {
        0.0
    };

    let params = WorldGenParams {
        seed: args.seed.unwrap_or(defaults.seed),
        world_size: args.size.into(),
        water_density,
        ..defaults
    };

    let height_map = HeightMap::generate(&params);
    let mut elevation_map = ElevationMap::from_height_map(&height_map, &params);
    let river_result = if args.water {
        carve_rivers(&height_map, &mut elevation_map, &params)
    } else {
        Default::default()
    };
    let spawn_tile = find_safe_spawn_tile(&elevation_map);

    render_elevation_preview_png(
        &elevation_map,
        Some(spawn_tile),
        args.tile_pixels,
        &args.output,
    )?;

    println!(
        "Wrote {} ({}x{} tiles @ {}px/tile, water={}): {} rivers, {} river tiles carved, spawn at {:?}",
        args.output.display(),
        elevation_map.width(),
        elevation_map.height(),
        args.tile_pixels.max(1),
        args.water,
        river_result.river_paths.len(),
        river_result.carved_tile_count,
        spawn_tile,
    );

    Ok(())
}
