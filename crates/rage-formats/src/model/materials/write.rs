//! Writing changed materials into a model.

use rage_resource::rsc5::{At, Rsc5Editor};

use super::read::{name_field, pointer};
use super::*;
use crate::ytd_write::pointers_into;

/// Bytes of a texture structure that only names a texture elsewhere.
fn reference_size(layout: Layout) -> usize {
    if layout == Layout::Gta4 { 0x20 } else { 0x50 }
}

/// The changed model.
pub enum Output {
    /// The whole file (GTA IV, GTA V).
    File(Vec<u8>),
    /// Its memory (Red Dead Redemption 2; GTA VI, whose is as large as before).
    Resource(Resource),
}

/// A pointer still to be written: where, the added block it leads to.
struct Fixup {
    at: u64,
    block: usize,
}

/// Memory to be added.
struct New {
    data: Vec<u8>,
    /// A texture reference with its name behind it; else only a name.
    reference: bool,
}

struct Editor<'a> {
    layout: Layout,
    groups: &'a [Group],
    out: Resource,
    blocks: Vec<New>,
    fixups: Vec<Fixup>,
}

/// The model with `edits`, in its own memory plus what has to be added. `flags` are those of the file's header
/// (GTA IV: only the first).
pub fn apply(
    res: &Resource,
    layout: Layout,
    ext: &str,
    flags: (u32, u32),
    edits: &[Edit],
) -> Result<Output, ResourceError> {
    let groups = read::read(res, layout, ext)?;
    let mut editor = Editor { layout, groups: &groups, out: res.clone(), blocks: Vec::new(), fixups: Vec::new() };
    for edit in edits {
        editor.edit(edit)?;
    }
    editor.finish(flags)
}

impl Editor<'_> {
    fn put(&mut self, at: u64, bytes: &[u8]) -> Result<(), ResourceError> {
        self.out.bytes_mut(at, bytes.len())?.copy_from_slice(bytes);
        Ok(())
    }

    fn edit(&mut self, edit: &Edit) -> Result<(), ResourceError> {
        let groups = self.groups;
        let group = groups.get(edit.group).ok_or_else(|| bad(format!("the model has no drawable {}", edit.group)))?;
        let material = group
            .materials
            .get(edit.material)
            .ok_or_else(|| bad(format!("the drawable has no material {}", edit.material)))?;
        let param =
            |i: usize| material.params.get(i).ok_or_else(|| bad(format!("{}: no parameter {i}", material.shader)));
        match &edit.change {
            Change::Numbers(i, new) => self.numbers(param(*i)?, new),
            Change::Texture(i, name) => self.texture(group, param(*i)?, name.as_deref()),
            Change::Bucket(bucket) => self.bucket(material, *bucket),
            Change::Preset(name, bucket) => self.preset(material, name, *bucket),
        }
    }

    fn numbers(&mut self, param: &Param, new: &[f32]) -> Result<(), ResourceError> {
        let Value::Numbers(old) = &param.value else { return Err(bad(format!("{} is a texture", param.name))) };
        if new.len() != old.len() {
            return Err(bad(format!("{} takes {} numbers, not {}", param.name, old.len(), new.len())));
        }
        let first = param.places[0];
        let was = self.out.bytes(first, old.len() * 4)?.to_vec();
        let mut bytes = was.clone();
        for (v, b) in new.iter().zip(bytes.as_chunks_mut::<4>().0) {
            let now = f32::from_le_bytes(*b);
            // The game's own files have places without a number (NaN), which keep their bits.
            if *v == now || (v.is_nan() && now.is_nan()) {
                continue;
            }
            if !v.is_finite() {
                return Err(bad(format!("{}: not a number", param.name)));
            }
            *b = v.to_le_bytes();
        }
        for &at in &param.places {
            if self.out.bytes(at, was.len()).is_ok_and(|b| b == was) {
                self.put(at, &bytes)?;
            }
        }
        Ok(())
    }

    /// Stores a pointer in the slots that hold what the first one does.
    fn point(&mut self, places: &[u64], to: u64) -> Result<(), ResourceError> {
        for at in self.same_slots(places)? {
            let bytes = to.to_le_bytes();
            self.put(at, &bytes[..if self.layout == Layout::Gta4 { 4 } else { 8 }])?;
            self.fixups.retain(|f| f.at != at);
        }
        Ok(())
    }

    /// Those of `places` that point where the first one does.
    fn same_slots(&self, places: &[u64]) -> Result<Vec<u64>, ResourceError> {
        let old = pointer(&self.out, self.layout, places[0])?;
        // The empty copies of an empty slot are not in use.
        let copies = if old == 0 { &places[..1] } else { places };
        Ok(copies.iter().copied().filter(|&at| pointer(&self.out, self.layout, at).is_ok_and(|p| p == old)).collect())
    }

    fn texture(&mut self, group: &Group, param: &Param, name: Option<&str>) -> Result<(), ResourceError> {
        if !matches!(param.value, Value::Texture { .. }) {
            return Err(bad(format!("{} takes numbers, not a texture", param.name)));
        }
        let Some(name) = name else { return self.point(&param.places, 0) };
        if self.layout == Layout::Gta6 {
            return self.key(param, name);
        }
        if name.is_empty() || name.len() > 127 || !name.bytes().all(|b| b.is_ascii_graphic() || b == b' ') {
            return Err(bad(format!("{name:?} is not a name for a texture")));
        }
        if let Some((_, own)) = group.textures.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
            return self.point(&param.places, *own);
        }
        let slots = self.same_slots(&param.places)?;
        let reference = self.reference_of(param)?;
        let stored = self.stored_name(reference, name)?;
        let mut data = match reference {
            Some(at) if self.name_in_place(at, slots.len(), &stored)? => return Ok(()),
            // The last word of GTA IV's is filling, and not always there.
            Some(at) => self.out.bytes(at, if self.layout == Layout::Gta4 { 0x1C } else { 0x50 })?.to_vec(),
            None => new_reference(self.layout),
        };
        data.resize(reference_size(self.layout), 0);
        data.extend(&stored);
        self.blocks.push(New { data, reference: true });
        for at in slots {
            self.fixups.retain(|f| f.at != at);
            self.fixups.push(Fixup { at, block: self.blocks.len() - 1 });
        }
        Ok(())
    }

    /// The reference to a texture elsewhere that the parameter's slot points at in the file: none for an empty slot,
    /// one of the model's own textures or a slot that already gets a new one.
    fn reference_of(&self, param: &Param) -> Result<Option<u64>, ResourceError> {
        let at = pointer(&self.out, self.layout, param.places[0])?;
        let own = self.groups.iter().any(|g| g.textures.iter().any(|(_, t)| *t == at));
        let pending = self.fixups.iter().any(|f| f.at == param.places[0]);
        Ok((at != 0 && !own && !pending).then_some(at))
    }

    /// GTA VI: another key of the texture pools for the slot.
    fn key(&mut self, param: &Param, name: &str) -> Result<(), ResourceError> {
        let key = u64::from_str_radix(name, 16).ok().filter(|k| *k != 0 && name.len() == 16);
        let key = key.ok_or_else(|| bad(format!("{name:?} is not the key of a texture (16 hexadecimal digits)")))?;
        // Where another slot of the model has it, that is what this one points at.
        for m in self.groups.iter().flat_map(|g| &g.materials) {
            for p in m.params.iter().filter(|p| matches!(p.value, Value::Texture { .. })) {
                let at = self.out.u64(p.places[0])?;
                if at != 0 && self.key_at(at)? == Some(key) {
                    return self.point(&param.places, at);
                }
            }
        }
        let at = self.out.u64(param.places[0])?;
        let place = if at == 0 { None } else { read::key_place(&self.out, at)? };
        let place = place.ok_or_else(|| bad(format!("{}: the slot is empty, and nothing can be added", param.name)))?;
        if self.pointers_into(at, 1) != 1 || self.pointers_into(place - 8, 16) != 1 {
            return Err(bad(format!(
                "{}: other slots of the model show the same texture, and nothing can be added to tell them apart",
                param.name
            )));
        }
        self.put(place, &key.to_le_bytes())
    }

    fn key_at(&self, texture: u64) -> Result<Option<u64>, ResourceError> {
        read::key_place(&self.out, texture)?.map(|k| self.out.u64(k)).transpose()
    }

    /// The name with its end, in the form the game stores it: GTA IV has names with and without `pack:/` and `.dds`.
    fn stored_name(&self, old: Option<u64>, name: &str) -> Result<Vec<u8>, ResourceError> {
        let mut text = name.to_owned();
        if let (Layout::Gta4, Some(old)) = (self.layout, old) {
            let old = self.out.string(pointer(&self.out, self.layout, old + name_field(self.layout))?)?;
            if old.starts_with("pack:/") {
                text.insert_str(0, "pack:/");
            }
            if old.to_ascii_lowercase().ends_with(".dds") {
                text.push_str(".dds");
            }
        }
        text.push('\0');
        Ok(text.into_bytes())
    }

    /// Writes the name over that of the reference at `at`, if it fits and only `slots` slots use the reference.
    fn name_in_place(&mut self, at: u64, slots: usize, name: &[u8]) -> Result<bool, ResourceError> {
        let place = pointer(&self.out, self.layout, at + name_field(self.layout))?;
        if place == 0 {
            return Ok(false);
        }
        let room = self.out.string(place)?.len() + 1;
        let used = |at: u64, len: usize| self.pointers_into(at, len);
        if name.len() > room || used(at, 1) != slots || used(place, room) != 1 {
            return Ok(false);
        }
        let mut bytes = name.to_vec();
        bytes.resize(room, 0);
        self.put(place, &bytes)?;
        Ok(true)
    }

    fn pointers_into(&self, at: u64, len: usize) -> usize {
        if self.layout != Layout::Gta4 {
            return pointers_into(&self.out, at, len);
        }
        let to = at..at + len as u64;
        self.out.system.as_chunks::<4>().0.iter().filter(|b| to.contains(&u64::from(u32::from_le_bytes(**b)))).count()
    }

    fn bucket(&mut self, material: &Material, bucket: u8) -> Result<(), ResourceError> {
        if bucket > 7 {
            return Err(bad(format!("there is no draw bucket {bucket}: 0 to 7")));
        }
        let mask = (1u32 << bucket | 0xFF00).to_le_bytes();
        let s = material.at;
        let (at, mask_at) = match self.layout {
            Layout::Gta4 => return self.put(s + 0x09, &[bucket]),
            Layout::Legacy => (s + 0x11, s + 0x20),
            Layout::Enhanced | Layout::Rdr2 | Layout::Gta6 => (s + 0x39, s + 0x3C),
        };
        let old = self.out.u8(at)?;
        // The highest bit is something else.
        self.put(at, &[bucket | old & 0x80])?;
        self.mask(mask_at, old & 0x7F, mask)
    }

    /// Writes the bucket mask at `at`, if the old one is that of the old bucket.
    fn mask(&mut self, at: u64, old: u8, new: [u8; 4]) -> Result<(), ResourceError> {
        if self.out.u32(at)? & 0xFFFF == 1u32.checked_shl(old.into()).unwrap_or(0) | 0xFF00 {
            self.put(at, &new[..2])?;
        }
        Ok(())
    }

    fn preset(&mut self, material: &Material, name: &str, bucket: u8) -> Result<(), ResourceError> {
        let s = material.at;
        match self.layout {
            Layout::Gta4 => {
                self.blocks.push(New { data: [name.as_bytes(), b".sps\0"].concat(), reference: false });
                self.fixups.retain(|f| f.at != s + 0x48);
                self.fixups.push(Fixup { at: s + 0x48, block: self.blocks.len() - 1 });
            }
            Layout::Legacy => self.put(s + 0x18, &preset_hash(name).to_le_bytes())?,
            Layout::Enhanced | Layout::Rdr2 | Layout::Gta6 => {
                return Err(bad("the models of this game do not keep a preset, only when they are drawn"));
            }
        }
        self.bucket(material, bucket)
    }

    fn finish(mut self, flags: (u32, u32)) -> Result<Output, ResourceError> {
        // What nothing points at any more (a slot changed twice) is left out.
        let mut used: Vec<usize> = self.fixups.iter().map(|f| f.block).collect();
        used.sort_unstable();
        used.dedup();
        let (field, size) = (name_field(self.layout), reference_size(self.layout));
        let blocks = std::mem::take(&mut self.blocks);
        let blocks: Vec<New> = (0..).zip(blocks).filter(|(b, _)| used.contains(b)).map(|(_, n)| n).collect();
        let slots =
            |k: usize| -> Vec<u64> { self.fixups.iter().filter(|f| used[k] == f.block).map(|f| f.at).collect() };
        match self.layout {
            Layout::Gta4 => {
                let mut e = Rsc5Editor::new(&self.out, flags.0)?;
                for (k, New { data, reference }) in blocks.into_iter().enumerate() {
                    let block = e.add_system(data);
                    slots(k).into_iter().for_each(|at| e.point(At::Kept(at), block));
                    if reference {
                        e.point_into(At::In(block, field as usize), block, size);
                    }
                }
                Ok(Output::File(e.build()?))
            }
            // Nothing was added: its slots only get what the model has.
            Layout::Gta6 => Ok(Output::Resource(self.out)),
            Layout::Rdr2 => {
                let mut out = crate::ybn_write::Appender { system: std::mem::take(&mut self.out.system) };
                for (k, New { data, .. }) in blocks.iter().enumerate() {
                    let at = out.add(data);
                    out.put_u64(at + field, at + size as u64);
                    slots(k).into_iter().for_each(|slot| out.put_u64(slot, at));
                }
                let mut system = out.system;
                if !blocks.is_empty() {
                    crate::ybn_write::finish_pages(&mut system)?;
                }
                Ok(Output::Resource(Resource { system, ..self.out }))
            }
            Layout::Legacy | Layout::Enhanced => {
                let pointers: Vec<(usize, u64)> =
                    (0..blocks.len()).flat_map(|k| slots(k).into_iter().map(move |at| (k, at))).collect();
                let file = crate::model_textures::append_references(
                    &self.out,
                    flags,
                    blocks.into_iter().map(|n| n.data).collect(),
                    &pointers,
                    (field, size as u64),
                )?;
                Ok(Output::File(file))
            }
        }
    }
}

/// A reference as the game's files have them, without its name.
fn new_reference(layout: Layout) -> Vec<u8> {
    let mut data = vec![0u8; reference_size(layout)];
    let words: &[(usize, u32)] = match layout {
        Layout::Gta4 => &[(0x00, 0x006B_675C), (0x08, 0x0001_0002)],
        Layout::Legacy => &[(0x00, 0x4061_87F8), (0x04, 1), (0x30, 0x0002_0001)],
        Layout::Enhanced => &[
            (0x00, 0x406B_7940),
            (0x04, 1),
            (0x10, 0x0026_0000),
            (0x1C, 0x0001_0001),
            (0x20, 0x0001_00FF),
            (0x24, 0x0001_0000),
        ],
        Layout::Rdr2 | Layout::Gta6 => &[
            (0x00, 0x4091_00B0),
            (0x04, 1),
            (0x10, 0x1000_0000),
            (0x1C, 0x0001_0001),
            (0x20, 0xFF),
            (0x24, 0x0001_0000),
        ],
    };
    for &(at, v) in words {
        data[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    data
}
