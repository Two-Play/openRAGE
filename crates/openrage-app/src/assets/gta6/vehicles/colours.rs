//! The colours the game gives a vehicle.
//!
//! A vehicle's file in `vehicle_metadata.rpf` has presets (type `FC1C7000`):
//! how the vehicle is put on the road, with its parts, liveries and paints by
//! their odds. Each lists the body colours that come of it (`colours`): a
//! colour as often as it is likely, up to 400 of them, or a single one. A
//! preset without any names another that has them (`7E8839F4`).
//!
//! * A colour is a number with red in its lowest byte, then green and blue,
//!   and linear. The paints of the game's own list are written the same way
//!   but encoded for the screen: `Red` is 9E0000, `Orange` AB6800, `Blue`
//!   0F1C69. 220 of the 237 colours of all vehicles are one of these.
//! * Presets have tags. All that are for the road have `7058DFE1`; besides
//!   that there are `Clean`, `USED`, `POLICE` and others without a known name.

use std::path::Path;

use roxmltree::{Document, Node};

use super::super::{Folder, child, child_hash, items_of, list, value_hash};
use super::METADATA;
use crate::assets::paint::Paint;

const PRESET: u32 = 0xFC1C_7000;
const TAGS: &str = "hash_78BFFE24";
const COLOURS: &str = "colours";
/// The field naming the preset that has the colours.
const COLOURS_OF: &str = "hash_7E8839F4";
const ON_THE_ROAD: u32 = 0x7058_DFE1;
/// The silver of the rims: which rims a vehicle has is not read.
const SILVER: [u8; 3] = [164, 166, 170];

/// A vehicle's body colours and how often each is listed, the most frequent first.
#[derive(Debug, Default, PartialEq, Eq)]
pub(in super::super) struct Colours(Vec<([u8; 3], u32)>);

impl Colours {
    /// Those of the vehicle whose metadata is at `meta_path` and whose model is at `model_path`.
    pub(in super::super) fn of_file(game_dir: &Path, meta_path: &str, model_path: &str) -> Self {
        let read = || {
            let metadata = Folder::open(game_dir, METADATA)?;
            let file = metadata.files().into_iter().find(|f| f.path == meta_path)?;
            metadata.xml(&file)
        };
        let xml = read().unwrap_or_default();
        Document::parse(&xml).map(|doc| Self::in_file(&doc, model_path)).unwrap_or_default()
    }

    /// Those of the preset the vehicle is shown in: one for the road, that of the police for its
    /// vehicles, a clean one before others.
    pub(in super::super) fn in_file(doc: &Document, model_path: &str) -> Self {
        let presets: Vec<Node> = items_of(doc, PRESET).collect();
        let police = model_path.to_ascii_lowercase().contains("/vehicles_police.rpf/");
        let mut found: Vec<((bool, bool, bool), Vec<u32>)> = Vec::new();
        for preset in &presets {
            let tags: Vec<u32> = list(*preset, TAGS).iter().filter_map(|t| t.text()).map(tag).collect();
            let has = |name: u32| tags.contains(&name);
            let mut colours = colours_of(*preset);
            if colours.is_empty()
                && let Some(other) = child_hash(*preset, COLOURS_OF)
            {
                let named = presets.iter().find(|p| child_hash(**p, "name") == Some(other));
                colours = named.map(|p| colours_of(*p)).unwrap_or_default();
            }
            if !colours.is_empty() {
                let rank = (!has(ON_THE_ROAD), has(tag("POLICE")) != police, !has(tag("Clean")));
                found.push((rank, colours));
            }
        }
        // The first of the best.
        found.into_iter().min_by_key(|(rank, _)| *rank).map(|(_, colours)| Self::counted(&colours)).unwrap_or_default()
    }

    fn counted(numbers: &[u32]) -> Self {
        let mut counted: Vec<([u8; 3], u32)> = Vec::new();
        for number in numbers {
            let [r, g, b, _] = number.to_le_bytes();
            let colour = [r, g, b].map(encoded);
            match counted.iter_mut().find(|(c, _)| *c == colour) {
                Some((_, n)) => *n += 1,
                None => counted.push((colour, 1)),
            }
        }
        counted.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        Self(counted)
    }

    pub(in super::super) fn paints(&self) -> Vec<Paint> {
        let paint =
            |primary| Paint { primary, secondary: primary, wheels: Some(SILVER), interior: None, dashboard: None };
        self.0.iter().map(|(colour, _)| paint(*colour)).collect()
    }

    /// Which of [`Self::paints`] the vehicle is shown in: rolled by `seed` with the game's odds.
    pub(in super::super) fn pick(&self, seed: u32) -> Option<usize> {
        let all = self.0.iter().map(|(_, n)| *n).sum::<u32>();
        let mut rolled = seed.checked_rem(all)?;
        self.0.iter().position(|(_, n)| {
            let here = rolled < *n;
            rolled = rolled.saturating_sub(*n);
            here
        })
    }
}

/// Tags are hashed like names, whatever their case.
fn tag(text: &str) -> u32 {
    value_hash(text.trim())
}

fn colours_of(preset: Node) -> Vec<u32> {
    let text = child(preset, COLOURS).and_then(|c| c.text()).unwrap_or_default();
    text.split_whitespace().filter_map(|n| n.parse().ok()).collect()
}

/// A linear value of a byte as the byte screens and pictures have.
fn encoded(linear: u8) -> u8 {
    let v = f32::from(linear) / 255.0;
    let v = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    (v * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAR: &str = "levels.rpf/vehicles/vehicles_vans.rpf/a.#ft";
    const POLICE: &str = "levels.rpf/vehicles/vehicles_police.rpf/a.#ft";

    /// A preset with its name, tags, colours and the one it names for them.
    fn preset(name: &str, tags: &str, colours: &str, other: &str) -> String {
        let tags: String = tags.split_whitespace().map(|t| format!("<Item>{t}</Item>")).collect();
        format!(
            "<Item type=\"hash_FC1C7000\"><name>{name}</name><hash_78BFFE24>{tags}</hash_78BFFE24>\
             <hash_7E8839F4>{other}</hash_7E8839F4><colours>{colours}</colours></Item>"
        )
    }

    fn read(presets: &[String], path: &str) -> Vec<([u8; 3], u32)> {
        let xml = format!("<R><Data>{}</Data></R>", presets.concat());
        Colours::in_file(&Document::parse(&xml).unwrap(), path).0
    }

    #[test]
    fn colours_are_counted_and_made_ready_for_the_screen() {
        // A light grey, black twice, a red; red is the lowest byte.
        let list = "4289572269 4278255873 4278255873 4278191464";
        let found = read(&[preset("a", "hash_7058DFE1", list, "")], CAR);
        assert_eq!(found[1], ([0xD7, 0xD7, 0xD7], 1));
        assert_eq!(found[0], ([0x0D; 3], 2));
        assert_eq!(found[2].0, [0xAB, 0x26, 0]);
    }

    #[test]
    fn the_clean_preset_for_the_road_counts_and_the_polices_for_the_police() {
        let presets = [
            preset("parts", "hash_5595783E Clean", "4278190081", ""),
            preset("used", "hash_7058DFE1 USED", "4278190082", ""),
            preset("police", "POLICE hash_7058DFE1", "4278190083", ""),
            preset("clean", "Clean hash_7058DFE1", "4278190084", ""),
        ];
        let red = |path: &str| read(&presets, path)[0].0[0];
        assert_eq!(red(CAR), encoded(4));
        assert_eq!(red(POLICE), encoded(3));
        assert_eq!(read(&presets[..1], CAR)[0].0[0], encoded(1), "better than none");
    }

    #[test]
    fn a_preset_can_take_the_colours_of_another() {
        let presets = [
            preset("road", "Clean hash_7058DFE1", "", "greys"),
            preset("greys", "", "4278190096 4278190097", ""),
            preset("lost", "hash_7058DFE1", "", "nowhere"),
        ];
        assert_eq!(read(&presets, CAR).len(), 2);
        assert!(read(&presets[2..], CAR).is_empty());
    }

    #[test]
    fn colours_are_rolled_with_the_odds_of_the_list() {
        let colours = Colours(vec![([1; 3], 3), ([2; 3], 1)]);
        let rolled: Vec<_> = (0..8).map(|seed| colours.pick(seed).unwrap()).collect();
        assert_eq!(rolled, [0, 0, 0, 1, 0, 0, 0, 1]);
        assert_eq!(colours.paints().len(), 2);
        assert_eq!(Colours::default().pick(7), None);
    }
}
