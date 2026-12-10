//! GTA VI: where the world has water.
//!
//! The game keeps the height of its water in a grid of textures
//! (`watersystemheightmap`), described by a grid atlas file
//! (`common:/data/levels/americas/water/watersystemheightmap.meta`): its
//! `origin` is the middle of the grid, `width` and `height` are its size in
//! metres, and the grid has a coarse texture for all of it (the "global
//! fallback", 16 m a texel) and fine tiles of `tileSize` metres. Texel rows
//! go from north to south.
//!
//! A texel is a 16-bit height: 0 to 65535 span 3200 m, from `zInflation`
//! below 0 (with 1000, 20480 is 0 m). The open sea is at 0. Towards the
//! land the height rises smoothly, along a rounded outline that does not
//! follow the coast: it reaches about 600 m ([`NO_SEA`]) where the sea ends,
//! and all land has that or more. Measured with the ground of the map: of
//! the places below 600, 92,000 squares of 32 m have ground under the sea
//! and almost none a model of water; of those above, none has. So the sea
//! is everywhere below that height, and the ground hides it where it is land.
//! Rivers, canals, pools and puddles are models of the map, not part of
//! this grid; all of them lie inside the outline.

use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use rage_formats::texture::{Format, Texture};
use rage_rpf::vfs::Node;

/// The file that describes the grid.
const GRID: &str = "common.rpf/data/levels/americas/water/watersystemheightmap.meta";
/// The archive with its textures.
const TEXTURES: &str = "levels.rpf/levels/americas/watersystemheightmap/watersystemheightmap.rpf";
/// The heights a texel spans (metres).
const SPAN: f32 = 3200.0;
/// Where the grid says this height or more, there is no sea (metres).
pub const NO_SEA: f32 = 600.0;

/// A grid atlas of the game, as its file describes it.
#[derive(Debug, Clone, PartialEq)]
pub struct Grid {
    /// The middle of the grid (x, y).
    pub origin: [f32; 2],
    /// Its size from west to east and from north to south (metres).
    pub size: [f32; 2],
    /// The side of a fine tile (metres).
    pub tile: f32,
    /// How far below 0 the lowest height is (metres).
    pub inflation: f32,
    /// The name of the coarse texture for the whole grid.
    pub fallback: String,
}

/// Reads a grid atlas file (`<GridAtlasInfo>`).
pub fn read_grid(xml: &str) -> Result<Grid> {
    let doc = roxmltree::Document::parse(xml).context("the grid file is not XML")?;
    let root = doc.root_element();
    let child = |name: &str| root.children().find(|n| n.has_tag_name(name));
    let number = |name: &str, attribute: &str| -> Result<f32> {
        let text = child(name).and_then(|n| n.attribute(attribute)).with_context(|| format!("no {name}"))?;
        text.trim().parse().with_context(|| format!("{name} is not a number: {text}"))
    };
    let fallback = child("globalFallbackTextureName").and_then(|n| n.text()).map(str::trim).unwrap_or_default();
    ensure!(!fallback.is_empty(), "no globalFallbackTextureName");
    let grid = Grid {
        origin: [number("origin", "x")?, number("origin", "y")?],
        size: [number("width", "value")?, number("height", "value")?],
        tile: number("tileSize", "value")?,
        inflation: number("zInflation", "value")?,
        fallback: fallback.to_owned(),
    };
    ensure!(grid.size.iter().all(|s| *s > 0.0) && grid.tile > 0.0, "the grid has no size");
    Ok(grid)
}

/// The height of the water over the world, from the grid's coarse texture.
#[derive(Debug, Clone, PartialEq)]
pub struct WaterMap {
    /// The west and north edges of the grid.
    pub west: f32,
    pub north: f32,
    /// Its size from west to east and from north to south (metres).
    pub size: [f32; 2],
    pub columns: u32,
    pub rows: u32,
    /// Heights in metres, row by row from the north.
    pub heights: Vec<f32>,
}

impl WaterMap {
    /// The heights of a 16-bit texture of `grid`.
    pub fn new(grid: &Grid, texture: &Texture) -> Result<Self> {
        ensure!(texture.format == Format::R16_UNORM, "the water texture is {:?}, not R16_UNORM", texture.format);
        let (columns, rows) = (texture.width, texture.height);
        let count = columns as usize * rows as usize;
        let Some(texels) = texture.data.get(..count * 2) else { bail!("the water texture is too short") };
        let heights = texels
            .as_chunks::<2>()
            .0
            .iter()
            .map(|t| f32::from(u16::from_le_bytes(*t)) * SPAN / 65535.0 - grid.inflation);
        Ok(WaterMap {
            west: grid.origin[0] - grid.size[0] / 2.0,
            north: grid.origin[1] + grid.size[1] / 2.0,
            size: grid.size,
            columns,
            rows,
            heights: heights.collect(),
        })
    }

    /// The height at the texel a place lies in; `None` outside the grid.
    pub fn height_at(&self, x: f32, y: f32) -> Option<f32> {
        let u = (x - self.west) / self.size[0];
        let v = (self.north - y) / self.size[1];
        if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
            return None;
        }
        let column = ((u * self.columns as f32) as u32).min(self.columns - 1);
        let row = ((v * self.rows as f32) as u32).min(self.rows - 1);
        self.heights.get((row * self.columns + column) as usize).copied()
    }
}

/// The height of the water in the game's world.
pub fn load(game: &Path) -> Result<WaterMap> {
    let grid = read_grid(&String::from_utf8_lossy(&read(game, GRID)?))?;
    let vpath = format!("{TEXTURES}/{}.#td", grid.fallback);
    let Node::Rpf9File(rpf, i) = rage_mods::resolve(game, &vpath, None)?.0 else { bail!("{vpath} is not a file") };
    let dictionary = crate::textures::gta6_dictionary(&rpf, i)?;
    let texture = dictionary.textures.first().with_context(|| format!("{vpath} has no texture"))?;
    WaterMap::new(&grid, texture)
}

fn read(game: &Path, vpath: &str) -> Result<Vec<u8>> {
    match rage_mods::resolve(game, vpath, None)?.0 {
        Node::Rpf9File(rpf, i) => Ok(rpf.read_at(i)?),
        _ => bail!("{vpath} is not a file"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRID_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<GridAtlasInfo>
	<type>GS_TYPE_2D_TEXTURE_ATLAS</type>
	<globalFallbackTextureName>watersystemheightmap_gfb</globalFallbackTextureName>
	<origin x="-5120.0" y="7680.0" z="0.0" />
	<width value="16384" />
	<height value="33792" />
	<tileSize value="512" />
	<zInflation value="1000.0" />
	<sectorOverrides>
		<Item><sectorName>mapswap_tblux</sectorName></Item>
	</sectorOverrides>
</GridAtlasInfo>"#;

    #[test]
    fn grid_files_are_read() {
        let grid = read_grid(GRID_XML).unwrap();
        assert_eq!(
            grid,
            Grid {
                origin: [-5120.0, 7680.0],
                size: [16384.0, 33792.0],
                tile: 512.0,
                inflation: 1000.0,
                fallback: "watersystemheightmap_gfb".into(),
            }
        );
        assert!(read_grid("<GridAtlasInfo><width value=\"1\" /></GridAtlasInfo>").is_err());
    }

    fn texture(width: u32, height: u32, texels: &[u16]) -> Texture {
        Texture {
            name: "watersystemheightmap_gfb".into(),
            width,
            height,
            depth: 1,
            levels: 1,
            format: Format::R16_UNORM,
            dimension: rage_formats::texture::Dimension::Texture2D,
            usage: 0,
            data: texels.iter().flat_map(|t| t.to_le_bytes()).collect(),
        }
    }

    #[test]
    fn heights_are_placed_from_the_north_west() {
        let grid = read_grid(GRID_XML).unwrap();
        // Two columns of 8192 m, three rows of 11264 m.
        let map = WaterMap::new(&grid, &texture(2, 3, &[20480, 0, 65535, 20480, 20480, 40960])).unwrap();
        assert_eq!((map.west, map.north), (-13312.0, 24576.0));
        let near = |a: Option<f32>, b: f32| a.is_some_and(|a| (a - b).abs() < 0.05);
        // The sea is at 0, the lowest height `zInflation` below it.
        assert!(near(map.height_at(-13000.0, 24000.0), 0.0));
        assert!(near(map.height_at(-1000.0, 24000.0), -1000.0));
        assert!(near(map.height_at(-13000.0, 10000.0), 2200.0));
        assert!(near(map.height_at(3000.0, -5000.0), 1000.0));
        assert_eq!(map.height_at(-14000.0, 0.0), None);
        assert_eq!(map.height_at(0.0, -9300.0), None);
    }

    #[test]
    fn other_textures_are_refused() {
        let grid = read_grid(GRID_XML).unwrap();
        let mut wrong = texture(2, 1, &[0, 0]);
        wrong.format = Format::R8_UNORM;
        assert!(WaterMap::new(&grid, &wrong).is_err());
        assert!(WaterMap::new(&grid, &texture(2, 2, &[0, 0])).is_err());
    }
}
