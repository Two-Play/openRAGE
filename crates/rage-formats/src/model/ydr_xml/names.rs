//! The names behind the hashes of shaders and their parameters. The list is in
//! `rdr2_shader_names.txt`, taken from the shader presets of Sollumz (MIT).

use std::collections::HashMap;
use std::sync::OnceLock;

use super::build::name_hash;

const LIST: &str = include_str!("rdr2_shader_names.txt");

fn table() -> &'static HashMap<u32, &'static str> {
    static TABLE: OnceLock<HashMap<u32, &'static str>> = OnceLock::new();
    TABLE.get_or_init(|| LIST.lines().filter(|l| !l.is_empty()).map(|n| (name_hash(n), n)).collect())
}

/// The name of `hash`, if it is known.
pub(crate) fn known(hash: u32) -> Option<&'static str> {
    table().get(&hash).copied()
}

/// The name of `hash`, or `unk_0x<hash>`, which reads back to the same hash.
pub(crate) fn name_of(hash: u32) -> String {
    known(hash).map_or_else(|| format!("unk_0x{hash:08X}"), str::to_owned)
}
