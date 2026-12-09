//! Names of the world's terrain: cells, their models and textures, and the
//! pause menu's map tiles. See `docs/scarlett-engine-notes.md` ("Map tiles").
//!
//! A cell is 512 m and named `<n|s><row>_<e|w><column>`, two digits each: a
//! non-negative index `i` is written `n`/`e` and `i + 1`, a negative one `s`/`w`
//! and `-i`. A cell has 8 × 8 parts, numbered 1 to 64.

/// Cell rows and columns tried on each side of the origin (`n01`–`n40`,
/// `s01`–`s40`): the world is about 40 cells wide, 20 each way.
pub const CELLS_EACH_WAY: u32 = 40;
/// Rows of cells: north then south.
pub const CELL_ROWS: u32 = 2 * CELLS_EACH_WAY;
/// Parts in a cell.
pub const PARTS: u32 = 64;

/// The names of the pause menu's map layers (dictionaries
/// `minimap_<tile>_<layer>`).
pub const MINIMAP_LAYERS: [&str; 5] =
    ["3d01_water_std", "3d01_terrain_std", "3d01_buildings_std", "3d01_routes_std", "3d01_reflections"];
/// Tile rows that exist: `n13` to `n01`, then `s01` to `s11`.
pub const MINIMAP_ROWS: u32 = 24;

fn axis(index: u32, positive: char, negative: char) -> String {
    let side = if index < CELLS_EACH_WAY { positive } else { negative };
    format!("{side}{:02}", index % CELLS_EACH_WAY + 1)
}

/// The row of a cell, `index` below [`CELL_ROWS`]: `n01` to `n40`, then `s01` to `s40`.
fn row(index: u32) -> String {
    axis(index, 'n', 's')
}

fn column(index: u32) -> String {
    axis(index, 'e', 'w')
}

/// Calls `try_name` with the name of each cell in a row of cells, `index`
/// below [`CELL_ROWS`].
pub fn cells(index: u32, try_name: &mut dyn FnMut(&str)) {
    if index < CELL_ROWS {
        let row = row(index);
        (0..CELL_ROWS).for_each(|c| try_name(&format!("{row}_{}", column(c))));
    }
}

/// Calls `try_name` with the names of the terrain models of a row of cells:
/// `<cell>_<part>_hd`, and with `children` the `<cell>_<part>_slod_children`
/// dictionaries.
pub fn model_names(index: u32, children: bool, try_name: &mut dyn FnMut(&str)) {
    let suffix = if children { "slod_children" } else { "hd" };
    cells(index, &mut |cell| (1..=PARTS).for_each(|part| try_name(&format!("{cell}_{part:03}_{suffix}"))));
}

/// Calls `try_name` with the names of the textures of a row of cells.
pub fn texture_names(index: u32, try_name: &mut dyn FnMut(&str)) {
    const LAYERS: [&str; 4] = ["ab", "nm", "ma", "mb"];
    cells(index, &mut |cell| {
        for extra in ["nm", "tint", "grass_mask", "lod_nm", "lod_mb"] {
            try_name(&format!("{cell}_{extra}"));
        }
        for layer in LAYERS {
            try_name(&format!("{cell}_slod_{layer}"));
            for part in 1..=PARTS {
                try_name(&format!("{cell}_lod_{part:03}_{layer}"));
            }
        }
    });
}

/// Calls `try_name` with the names of the map tiles of a row of tiles,
/// `index` below [`MINIMAP_ROWS`]: `minimap_<tile>_<layer>`, the tile like
/// `s08w08` (a cell's name without the underscore).
pub fn minimap_names(index: u32, try_name: &mut dyn FnMut(&str)) {
    if index >= MINIMAP_ROWS {
        return;
    }
    // 13 rows north, 11 south; 7 columns east, 14 west.
    let row = if index < 13 { format!("n{:02}", 13 - index) } else { format!("s{:02}", index - 12) };
    let columns = (1..=7).map(|c| format!("e{c:02}")).chain((1..=14).map(|c| format!("w{c:02}")));
    for column in columns {
        for layer in MINIMAP_LAYERS {
            try_name(&format!("minimap_{row}{column}_{layer}"));
        }
    }
}

/// A terrain model's cell and part from its name: `<cell>_<part>_hd`,
/// `<cell>_<part>_lod` or `<cell>_<part>_slod_children` (an extension is
/// ignored, case too).
pub fn model_cell(name: &str) -> Option<(String, u32)> {
    let name = name.rsplit('/').next().unwrap_or(name).to_ascii_lowercase();
    let stem = name.rsplit_once('.').map_or(name.as_str(), |(stem, _)| stem);
    let rest = ["_hd", "_lod", "_slod_children"].iter().find_map(|suffix| stem.strip_suffix(suffix))?;
    let (cell, part) = rest.rsplit_once('_')?;
    let part: u32 = part.parse().ok().filter(|p| part.len() == 3 && (1..=PARTS).contains(p))?;
    let digits = |s: &str, side: [u8; 2]| {
        s.len() == 3 && side.contains(&s.as_bytes()[0]) && s[1..].bytes().all(|b| b.is_ascii_digit())
    };
    let (r, c) = cell.split_once('_')?;
    (digits(r, *b"ns") && digits(c, *b"ew")).then(|| (cell.to_owned(), part))
}
