//! Editing of Red Dead Redemption 2 particle dictionaries (`.ypt`, resource version 81).
//!
//! The file is a virtual segment (pointers `0x50000000 + offset`) followed by a physical one (`0x60000000 +
//! offset`, the GPU data of the `keyframeTexture` tables). Edits are made in place when the size allows it and by
//! appending to the end of the virtual segment otherwise, so offsets and pointers of everything else stay valid.
//!
//! Objects are delimited without knowing every structure: the *region* of an object runs from its address to the next
//! address any pointer refers to, and a *block* is a region reachable from the root plus the inline members after it
//! that nothing else points to (key lists inside a behaviour, arrays inside an effect). Copies are made block by block
//! (one owner per object, adjacent blocks stay adjacent, same alignment modulo 16): the game relocates every owned
//! object once, so anything else crashes it.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use rage_core::hash::joaat;
use rage_resource::{Resource, ResourceError};

use crate::world::ypt_model::{self, Key, KeyframeList};

mod copy;
mod graph;
mod keys;
mod rules;
#[cfg(test)]
mod tests;

pub use keys::{KeyEdit, write_in_place};

const BASE: u64 = 0x5000_0000;
const PBASE: u64 = 0x6000_0000;
/// Graph address of the first byte of the physical segment.
const PH: usize = 0x8000_0000;

/// An error of an edit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditError(pub String);

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for EditError {}

impl From<ResourceError> for EditError {
    fn from(e: ResourceError) -> Self {
        EditError(e.to_string())
    }
}

type Result<T> = std::result::Result<T, EditError>;

fn err<T>(msg: impl Into<String>) -> Result<T> {
    Err(EditError(msg.into()))
}

/// The kinds of rules a dictionary holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Effects,
    Emitters,
    Particles,
}

impl Kind {
    fn root(self) -> usize {
        match self {
            Kind::Effects => 0x28,
            Kind::Emitters => 0x30,
            Kind::Particles => 0x38,
        }
    }
    fn name_at(self) -> usize {
        if self == Kind::Particles { 0x190 } else { 0x20 }
    }
    /// Size of the head of a rule: its block has at least this much, even if something points into it.
    fn head(self) -> usize {
        match self {
            Kind::Effects => 0x210,
            Kind::Emitters => 0x260,
            Kind::Particles => 0x2c0,
        }
    }
}

/// An editable particle dictionary.
pub struct Ypt {
    pub v: Vec<u8>,
    pub p: Vec<u8>,
    /// Length of the physical segment when the file was read: the last original block ends there.
    p0: usize,
    ptrs: BTreeMap<usize, usize>,
    inc: HashMap<usize, Vec<usize>>,
    vt: Vec<usize>,
    pt: Vec<usize>,
    out: HashMap<usize, Vec<(usize, usize)>>,
    blocks: Option<(Vec<usize>, Vec<usize>)>,
    /// `(start, end)` of the blocks copied by the last [`Ypt::clone_blocks`], in the new addresses.
    pub last_spans: Vec<(usize, usize)>,
}

/// Sets the page counts in the pages info the root's second pointer leads to (if there is one): one system
/// page and at most one graphics page. The game writes the address of each page behind that block.
fn set_page_counts(system: &mut [u8], graphics: bool) {
    let Some(pointer) = system.get(8..16).and_then(|b| b.try_into().ok()).map(u64::from_le_bytes) else {
        return;
    };
    let Some(at) = pointer.checked_sub(BASE).and_then(|at| usize::try_from(at).ok()) else { return };
    if let Some(counts) = at.checked_add(8).and_then(|from| system.get_mut(from..from.checked_add(2)?)) {
        counts.copy_from_slice(&[1, u8::from(graphics)]);
    }
}

fn align(n: usize, to: usize) -> usize {
    n.div_ceil(to) * to
}

impl Ypt {
    pub fn new(res: &Resource) -> Result<Self> {
        if res.version != 81 {
            return err("not a Red Dead Redemption 2 resource (version 81)");
        }
        let mut y = Ypt {
            v: res.system.clone(),
            p: res.graphics.clone(),
            p0: res.graphics.len(),
            ptrs: BTreeMap::new(),
            inc: HashMap::new(),
            vt: Vec::new(),
            pt: Vec::new(),
            out: HashMap::new(),
            blocks: None,
            last_spans: Vec::new(),
        };
        y.refresh();
        Ok(y)
    }

    /// The pages as a resource. The game refuses (a RAGE placement error) loose files whose virtual segment is
    /// not a whole number of 0x10000 bytes once it is larger than 0x8000. The physical one is padded to 0x1000,
    /// or to 0x10000 once it is larger than that, so that each segment is one page.
    pub fn to_resource(&self) -> Resource {
        let mut v = self.v.clone();
        let mut p = self.p.clone();
        v.resize(align(v.len(), if v.len() > 0x8000 { 0x10000 } else { 0x1000 }), 0);
        p.resize(align(p.len(), if p.len() > 0x10000 { 0x10000 } else { 0x1000 }), 0);
        set_page_counts(&mut v, !p.is_empty());
        Resource { version: 81, system: v, graphics: p }
    }

    // ---- reading helpers -------------------------------------------------------------------------------

    pub fn u16(&self, at: usize) -> u16 {
        u16::from_le_bytes(self.v[at..at + 2].try_into().unwrap())
    }
    pub fn u32(&self, at: usize) -> u32 {
        u32::from_le_bytes(self.v[at..at + 4].try_into().unwrap())
    }
    pub fn u64(&self, at: usize) -> u64 {
        u64::from_le_bytes(self.v[at..at + 8].try_into().unwrap())
    }
    fn put(&mut self, at: usize, bytes: &[u8]) {
        self.v[at..at + bytes.len()].copy_from_slice(bytes);
    }
    fn put_ptr(&mut self, at: usize, target: usize) {
        self.put(at, &(BASE + target as u64).to_le_bytes());
    }
    fn put_u16s(&mut self, at: usize, a: u16, b: u16) {
        self.put(at, &a.to_le_bytes());
        self.put(at + 2, &b.to_le_bytes());
    }

    fn target(&self, val: u64) -> Option<usize> {
        if (BASE..BASE + self.v.len() as u64).contains(&val) {
            Some((val - BASE) as usize)
        } else if (PBASE..PBASE + self.p.len() as u64).contains(&val) {
            Some(PH + (val - PBASE) as usize)
        } else {
            None
        }
    }

    /// The pointer stored at `at`, as a graph address.
    pub fn ptr_at(&self, at: usize) -> Option<usize> {
        self.ptrs.get(&at).copied()
    }

    fn string_at(&self, t: usize) -> Option<String> {
        let end = self.v.get(t..)?.iter().take(160).position(|&b| b == 0)?;
        let s = &self.v[t..t + end];
        (end >= 1 && s.iter().all(|c| (32..127).contains(c))).then(|| String::from_utf8_lossy(s).into_owned())
    }

    // ---- dictionaries -----------------------------------------------------------------------------------

    fn root_dict(&self, kind: Kind) -> Result<usize> {
        self.ptr_at(kind.root()).ok_or_else(|| EditError(format!("{kind:?}: no dictionary in the root")))
    }

    /// `(hashes, values, (hash array, value array, hash n, hash cap, value n, value cap))`.
    #[allow(clippy::type_complexity)]
    fn dict_at(&self, d: usize) -> (Vec<u32>, Vec<usize>, (usize, usize, usize, usize, usize, usize)) {
        let (Some(hp), Some(vp)) = (self.ptr_at(d + 0x20), self.ptr_at(d + 0x30)) else {
            return (vec![], vec![], (0, 0, 0, 0, 0, 0));
        };
        let (hn, hc, vn, vc) = (
            self.u16(d + 0x28) as usize,
            self.u16(d + 0x2a) as usize,
            self.u16(d + 0x38) as usize,
            self.u16(d + 0x3a) as usize,
        );
        let hashes = (0..hn).map(|i| self.u32(hp + 4 * i)).collect();
        let values = (0..vn).filter_map(|i| self.ptr_at(vp + 8 * i)).collect();
        (hashes, values, (hp, vp, hn, hc, vn, vc))
    }

    /// Rules of a kind: `(hash, name, address)`.
    pub fn rules(&self, kind: Kind) -> Result<Vec<(u32, String, usize)>> {
        let (hs, vs, _) = self.dict_at(self.root_dict(kind)?);
        Ok(hs
            .into_iter()
            .zip(vs)
            .map(|(h, v)| (h, self.ptr_at(v + kind.name_at()).and_then(|n| self.string_at(n)).unwrap_or_default(), v))
            .collect())
    }

    pub fn find(&self, kind: Kind, name: &str) -> Result<usize> {
        let h = joaat(name);
        self.rules(kind)?
            .into_iter()
            .find(|(hash, n, _)| n == name || *hash == h)
            .map(|(_, _, o)| o)
            .ok_or_else(|| EditError(format!("{kind:?}: '{name}' not found")))
    }

    /// The addresses of the root, the dictionaries and the rules they hold: objects a copy shares.
    fn shared(&self) -> HashSet<usize> {
        let mut s = HashSet::from([0usize]);
        for kind in [Kind::Effects, Kind::Emitters, Kind::Particles] {
            if let Ok(d) = self.root_dict(kind) {
                s.insert(d);
                s.extend(self.dict_at(d).1);
            }
        }
        s
    }

    fn write_dict(&mut self, d: usize, pairs: &[(u32, usize)], in_place: bool) -> Result<()> {
        let (_, _, (hp, vp, hn, hc, vn, vc)) = self.dict_at(d);
        let n = pairs.len();
        let (hpos, vpos) = if in_place {
            if n > hn
                && (self.v[hp + 4 * hn..hp + 4 * n].iter().any(|&b| b != 0)
                    || self.v[vp + 8 * vn..vp + 8 * n].iter().any(|&b| b != 0))
            {
                return err("no free space after the dictionary arrays");
            }
            (hp, vp)
        } else {
            let hpos = align(self.v.len(), 16);
            self.v.resize(hpos + align(4 * n, 16), 0);
            let vpos = self.v.len();
            self.v.resize(vpos + 8 * n + 16, 0);
            self.put_ptr(d + 0x20, hpos);
            self.put_ptr(d + 0x30, vpos);
            (hpos, vpos)
        };
        for (i, &(h, o)) in pairs.iter().enumerate() {
            self.put(hpos + 4 * i, &h.to_le_bytes());
            self.put_ptr(vpos + 8 * i, o);
        }
        if in_place {
            for i in n..hn {
                self.put(hp + 4 * i, &[0; 4]);
            }
            for i in n..vn {
                self.put(vp + 8 * i, &[0; 8]);
            }
        }
        let (hcap, vcap) = if in_place { (n.max(hc), n.max(vc)) } else { (n, n) };
        self.put_u16s(d + 0x28, n as u16, hcap as u16);
        self.put_u16s(d + 0x38, n as u16, vcap as u16);
        self.refresh();
        Ok(())
    }

    /// Registers `name -> off` in a dictionary: same hash replaces, free capacity appends in place, otherwise the
    /// arrays are reallocated at the end (n+1). Hashes stay sorted.
    pub fn register(&mut self, kind: Kind, name: &str, off: usize) -> Result<()> {
        let d = self.root_dict(kind)?;
        let h = joaat(name);
        let (hs, vs, (_, _, hn, hc, vn, vc)) = self.dict_at(d);
        let mut pairs: Vec<(u32, usize)> = hs.iter().copied().zip(vs.iter().copied()).collect();
        let in_place = if let Some(p) = pairs.iter_mut().find(|(x, _)| *x == h) {
            p.1 = off;
            true
        } else {
            pairs.push((h, off));
            hn < hc && vn < vc
        };
        pairs.sort_unstable();
        self.write_dict(d, &pairs, in_place)
    }

    /// Sorts the three root dictionaries by hash (after a rename changed hashes).
    fn resort_dicts(&mut self) -> Result<()> {
        for kind in [Kind::Effects, Kind::Emitters, Kind::Particles] {
            let d = self.root_dict(kind)?;
            let (hs, vs, _) = self.dict_at(d);
            let mut pairs: Vec<(u32, usize)> = hs.into_iter().zip(vs).collect();
            pairs.sort_unstable();
            self.write_dict(d, &pairs, true)?;
        }
        Ok(())
    }

    // ---- names ------------------------------------------------------------------------------------------

    /// Renames the asset (root name pointer at `0x10`), in place when it fits.
    pub fn rename_asset(&mut self, new: &str) -> Result<()> {
        let Some(at) = self.ptr_at(0x10) else { return err("the root has no name") };
        let old = self.string_at(at).unwrap_or_default();
        if new.len() <= old.len() {
            self.v[at..at + old.len()].fill(0);
            self.v[at..at + new.len()].copy_from_slice(new.as_bytes());
        } else {
            let pos = self.new_string(new);
            self.put_ptr(0x10, pos);
        }
        self.refresh();
        Ok(())
    }

    fn new_string(&mut self, text: &str) -> usize {
        let pos = align(self.v.len(), 16);
        self.v.resize(pos, 0);
        self.v.extend(text.as_bytes());
        self.v.push(0);
        self.v.resize(align(self.v.len(), 16), 0);
        pos
    }

    /// Renames every string `old` to `new` (in place, `new` no longer than `old`) and every hash `joaat(old)` to
    /// `joaat(new)`, then keeps the dictionaries sorted. Returns `(strings, hashes)` changed.
    pub fn rename(&mut self, old: &str, new: &str) -> Result<(usize, usize)> {
        if new.len() > old.len() {
            return err(format!("'{new}' is longer than '{old}' ({} > {})", new.len(), old.len()));
        }
        let mut offs: BTreeSet<usize> = BTreeSet::new();
        for &t in self.ptrs.values() {
            if t < PH && self.string_at(t).as_deref() == Some(old) {
                offs.insert(t);
            }
        }
        if offs.is_empty() {
            return err(format!("string '{old}' not found"));
        }
        for &o in &offs {
            self.v[o..o + old.len()].fill(0);
            self.v[o..o + new.len()].copy_from_slice(new.as_bytes());
        }
        let (ho, hn) = (joaat(old), joaat(new));
        let mut n = 0;
        for i in (0..self.v.len().saturating_sub(3)).step_by(4) {
            if self.u32(i) == ho {
                self.put(i, &hn.to_le_bytes());
                n += 1;
            }
        }
        self.refresh();
        self.resort_dicts()?;
        Ok((offs.len(), n))
    }
}
