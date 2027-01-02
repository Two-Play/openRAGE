//! Particle effects in GTA IV cutscenes: the effect lists (`.wpfl`, see [`rage_formats::wpfl`]) of an episode, whose
//! effects [`crate::particles`] plays as a cutscene's `[EFFECTS]` say.

use std::path::Path;

use rage_formats::wpfl::{self, EffectList};

pub use crate::particles::*;

/// The effect lists an episode's cutscenes use, the episode's own first.
const LISTS: [&str; 3] =
    ["TLAD/pc/data/effects/gta_ep1.wpfl", "TBoGT/pc/data/effects/gta_ep2.wpfl", "pc/data/effects/gta_core.wpfl"];

impl Library {
    /// Reads the lists for the episode `episode` (`""`, `TLAD/`, `TBoGT/`, as
    /// [`crate::gta4_cutscene::episode`] gives it). Also returns problems
    /// (lists missing or unreadable).
    pub fn load(game: &Path, episode: &str) -> (Self, Vec<String>) {
        let mut lib = Library::default();
        let mut problems = Vec::new();
        let wanted = LISTS.iter().filter(|l| {
            let lower = l.to_ascii_lowercase();
            lower.starts_with("pc/") || (!episode.is_empty() && lower.starts_with(&episode.to_ascii_lowercase()))
        });
        for rel in wanted {
            let read = || -> anyhow::Result<EffectList> {
                let path = rage_rpf::vfs::find_case_insensitive(game, rel)
                    .ok_or_else(|| anyhow::anyhow!("not in the game folder"))?;
                let res = rage_resource::Resource::from_rsc5(&std::fs::read(path)?)?;
                Ok(wpfl::parse(&res)?)
            };
            match read() {
                Ok(list) => {
                    problems.extend(list.errors.iter().map(|e| format!("{rel}: {e}")));
                    lib.add(list);
                }
                Err(e) => problems.push(format!("{rel}: {e:#}")),
            }
        }
        (lib, problems)
    }
}
