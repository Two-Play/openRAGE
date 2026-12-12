//! Copies of rules and effects.

use super::*;

/// Position in the new data for a block that was at `a` in the old data: keeps `a % 16` in the copy (the copy starts
/// at `base` + position).
pub(super) fn fix_mod(len: usize, a: usize, base: usize) -> usize {
    let want = a % 16;
    let have = (base + len) % 16;
    len + (want + 16 - have) % 16
}

impl Ypt {
    /// Copies the blocks reachable from `roots` (without `stop`, default the root, dictionaries and rules) to the end
    /// of both segments, repointing every pointer into the copies. Returns `{old block start -> new start}`.
    pub fn clone_blocks(&mut self, roots: &[usize], stop: Option<HashSet<usize>>) -> HashMap<usize, usize> {
        let roots: Vec<usize> = roots.iter().map(|&r| self.block(r).0).collect();
        let stop: HashSet<usize> = stop.unwrap_or_else(|| self.shared());
        let stop: HashSet<usize> = stop.iter().map(|&x| self.block(x).0).filter(|x| !roots.contains(x)).collect();
        let mut objs = self.closure(&roots, &stop);
        objs.sort_unstable();
        let (v0, p0) = (self.v.len(), self.p.len());
        let (mut newv, mut newp): (Vec<u8>, Vec<u8>) = (Vec::new(), Vec::new());
        let mut mapping: HashMap<usize, usize> = HashMap::new();
        let mut spans: Vec<(usize, usize, usize)> = Vec::new();
        let mut prev_end: Option<usize> = None;
        for t in objs {
            if t >= PH {
                let (a, b) = self.region(t);
                prev_end = None;
                let pos = align(p0 + newp.len(), 0x200) - p0;
                newp.resize(pos, 0);
                mapping.insert(t, PH + p0 + pos);
                newp.extend_from_slice(&self.p[a - PH..b - PH]);
            } else {
                let (a, b) = self.block(t);
                let contiguous = prev_end == Some(a);
                prev_end = Some(b);
                // same remainder modulo 16 as the original (SSE reads), no padding between adjacent blocks
                let pos = if contiguous { newv.len() } else { fix_mod(newv.len(), a, v0) };
                newv.resize(pos, 0);
                mapping.insert(t, v0 + pos);
                newv.extend_from_slice(&self.v[a..b]);
                spans.push((a, b, v0 + pos));
            }
        }
        let mut writes: Vec<(usize, u64)> = Vec::new();
        for &(a, b, na) in &spans {
            for (sl, t) in self.slots_in(a, b) {
                let blk = self.block(t).0;
                if let Some(&m) = mapping.get(&blk) {
                    let x = m + (t - blk);
                    let val = if x < PH { BASE + x as u64 } else { PBASE + (x - PH) as u64 };
                    writes.push((na - v0 + (sl - a), val));
                }
            }
        }
        for (at, val) in writes {
            newv[at..at + 8].copy_from_slice(&val.to_le_bytes());
        }
        newv.resize(align(newv.len(), 16), 0);
        newp.resize(align(p0 + newp.len(), 512) - p0, 0);
        self.v.extend(newv);
        self.p.extend(newp);
        self.last_spans = spans.iter().map(|&(a, b, na)| (na, na + (b - a))).collect();
        self.refresh();
        mapping.into_iter().filter(|&(k, _)| k < PH).collect()
    }

    /// In `[a, b)`: pointers to strings `old` get a new string `new` and hashes `joaat(old)` become `joaat(new)`.
    pub(super) fn rename_in_span(&mut self, a: usize, b: usize, old: &str, new: &str) {
        for (s, t) in self.slots_in(a, b) {
            if self.string_at(t).as_deref() == Some(old) {
                let pos = self.new_string(new);
                self.put_ptr(s, pos);
            }
        }
        let (ho, hn) = (joaat(old), joaat(new));
        for i in (a..b.saturating_sub(3)).step_by(4) {
            if self.u32(i) == ho {
                self.put(i, &hn.to_le_bytes());
            }
        }
        self.refresh();
    }

    /// An independent copy of a rule under a new name, registered in its dictionary. Returns its address.
    pub fn clone_rule(&mut self, kind: Kind, src: &str, new: &str) -> Result<usize> {
        let off = self.find(kind, src)?;
        let start = self.block(off).0;
        let new_off = *self
            .clone_blocks(&[off], None)
            .get(&start)
            .ok_or_else(|| EditError(format!("cannot copy block {start:#x}")))?;
        let (a, b) = self.last_spans.iter().copied().find(|s| s.0 == new_off).unwrap_or((new_off, new_off + 0x400));
        self.rename_in_span(a, b, src, new);
        self.register(kind, new, new_off)?;
        Ok(new_off)
    }

    /// The events of an effect (addresses).
    pub fn events(&self, effect: usize) -> Vec<usize> {
        let Some(arr) = self.ptr_at(effect + 0x38) else { return vec![] };
        (0..self.u16(effect + 0x40) as usize).filter_map(|i| self.ptr_at(arr + 8 * i)).collect()
    }

    /// Points an event at other emitter / particle rules (addresses of rules of the dictionaries).
    pub fn set_event_rules(&mut self, event: usize, emitter: Option<usize>, particle: Option<usize>) -> Result<()> {
        let (a, b) = self.block(event);
        let em: HashSet<usize> = self.dict_at(self.root_dict(Kind::Emitters)?).1.into_iter().collect();
        let pa: HashSet<usize> = self.dict_at(self.root_dict(Kind::Particles)?).1.into_iter().collect();
        for (s, t) in self.slots_in(a, b) {
            for (want, group) in [(emitter, &em), (particle, &pa)] {
                if let Some(w) = want
                    && group.contains(&t)
                {
                    self.put_ptr(s, w);
                }
            }
        }
        self.refresh();
        Ok(())
    }

    /// In the copied blocks `spans` of an effect, moves the references that enter the rule the event pointed to
    /// onto the new rule (same relative position).
    pub(super) fn remap_interior(
        &mut self,
        spans: &[(usize, usize)],
        event: usize,
        emitter: Option<usize>,
        particle: Option<usize>,
    ) -> Result<()> {
        let (a, b) = self.block(event);
        let mut olds: HashMap<Kind, usize> = HashMap::new();
        for kind in [Kind::Emitters, Kind::Particles] {
            let set: HashSet<usize> = self.dict_at(self.root_dict(kind)?).1.into_iter().collect();
            for (s, t) in self.slots_in(a, b) {
                if set.contains(&t) {
                    olds.insert(kind, t);
                    let _ = s;
                }
            }
        }
        for (kind, new) in [(Kind::Emitters, emitter), (Kind::Particles, particle)] {
            let (Some(new), Some(&old)) = (new, olds.get(&kind)) else { continue };
            let end = old + kind.head();
            let slots: Vec<(usize, usize)> = spans.iter().flat_map(|&(lo, hi)| self.slots_in(lo, hi)).collect();
            for (s, t) in slots {
                if (old..end).contains(&t) && !(a..b).contains(&s) {
                    self.put_ptr(s, new + (t - old));
                }
            }
        }
        self.refresh();
        Ok(())
    }

    /// Replaces the event list of an effect (event addresses, at most the capacity).
    pub fn set_events(&mut self, effect: usize, events: &[usize]) -> Result<()> {
        let Some(arr) = self.ptr_at(effect + 0x38) else { return err("effect without event list") };
        let cap = self.u16(effect + 0x42) as usize;
        if events.len() > cap {
            return err(format!("at most {cap} events"));
        }
        for i in 0..cap {
            match events.get(i) {
                Some(&e) => self.put_ptr(arr + 8 * i, e),
                None => self.put(arr + 8 * i, &[0; 8]),
            }
        }
        self.put(effect + 0x40, &(events.len() as u16).to_le_bytes());
        self.refresh();
        Ok(())
    }

    /// A new effect `new` copied from `src` (events included, they belong to the effect). `events` may repoint
    /// events at other rules: `(event index, emitter name, particle name)`.
    pub fn clone_effect(
        &mut self,
        src: &str,
        new: &str,
        repoint: &[(usize, Option<String>, Option<String>)],
    ) -> Result<usize> {
        let eff = self.clone_rule(Kind::Effects, src, new)?;
        let spans = self.last_spans.clone();
        let events = self.events(eff);
        for (idx, em, pa) in repoint {
            let Some(&ev) = events.get(*idx) else { return err(format!("{new}: no event {idx}")) };
            let em = em.as_deref().map(|n| self.find(Kind::Emitters, n)).transpose()?;
            let pa = pa.as_deref().map(|n| self.find(Kind::Particles, n)).transpose()?;
            self.remap_interior(&spans, ev, em, pa)?;
            self.set_event_rules(ev, em, pa)?;
        }
        Ok(eff)
    }
}
