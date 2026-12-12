//! Keyframe lists, the baked rows of colour and size, and the edits of them.

use super::*;

pub(super) fn f16_to_f32(h: u16) -> f32 {
    let (s, e, m) = ((h >> 15) as u32, ((h >> 10) & 0x1f) as i32, (h & 0x3ff) as u32);
    let v = match e {
        0 => (m as f32) * 2f32.powi(-24),
        31 => {
            if m == 0 {
                f32::INFINITY
            } else {
                f32::NAN
            }
        }
        _ => (1.0 + m as f32 / 1024.0) * 2f32.powi(e - 15),
    };
    if s == 1 { -v } else { v }
}

pub(super) fn f32_to_f16(f: f32) -> u16 {
    let b = f.to_bits();
    let s = ((b >> 16) & 0x8000) as u16;
    let e = ((b >> 23) & 0xff) as i32 - 127 + 15;
    let m = b & 0x7f_ffff;
    if f.is_nan() {
        return s | 0x7e00;
    }
    if e >= 31 {
        return s | 0x7c00;
    }
    if e <= 0 {
        if e < -10 {
            return s;
        }
        let m = (m | 0x80_0000) >> (1 - e);
        return s | ((m + 0x1000) >> 13) as u16;
    }
    let r = s | ((e as u16) << 10) | (m >> 13) as u16;
    // round to nearest
    if m & 0x1000 != 0 { r + 1 } else { r }
}

/// A curve sampled at `t`.
pub(super) fn sample(keys: &[Key], t: f32) -> Vec<f32> {
    let Some(first) = keys.first() else { return vec![] };
    if t <= first.time {
        return first.value.to_vec();
    }
    for w in keys.windows(2) {
        if t <= w[1].time {
            let f = if w[1].time > w[0].time { (t - w[0].time) / (w[1].time - w[0].time) } else { 0.0 };
            return (0..4).map(|i| w[0].value[i] + (w[1].value[i] - w[0].value[i]) * f).collect();
        }
    }
    keys.last().unwrap().value.to_vec()
}

/// A keyframe edit: `prop[#N]=v,v,v,v` | `prop=0:v,v;0.5:v,v;1:v,v` (curve) | `prop*=m,m,m,m`.
#[derive(Debug, Clone, PartialEq)]
pub struct KeyEdit {
    pub property: String,
    pub index: Option<usize>,
    pub mul: bool,
    pub keys: Vec<(f32, Vec<f32>)>,
}

impl KeyEdit {
    pub fn parse(spec: &str) -> Result<Self> {
        let mul = spec.contains("*=");
        let Some((target, text)) = spec.split_once(if mul { "*=" } else { "=" }) else {
            return err(format!("no '=' in '{spec}'"));
        };
        let (property, index) = parse_target(target, spec)?;
        let keys = text.split(';').map(|part| parse_key(part, spec)).collect::<Result<Vec<_>>>()?;
        check_keys(&keys, spec)?;
        if mul && keys.len() > 1 {
            return err(format!("'*=' takes a single group of values: {spec}"));
        }
        Ok(KeyEdit { property, index, mul, keys })
    }

    /// The edit applied to old values (values not given stay as they were).
    fn apply(&self, old: [f32; 4], values: &[f32]) -> [f32; 4] {
        std::array::from_fn(|i| match values.get(i) {
            Some(&v) if self.mul => old[i] * v,
            Some(&v) => v,
            None => old[i],
        })
    }

    /// The keys of `list` after the edit: one group of values changes every key, several replace the list.
    fn keys_for(&self, list: &KeyframeList) -> Vec<Key> {
        if self.keys.len() == 1 && !list.keys.is_empty() {
            return list
                .keys
                .iter()
                .map(|k| Key { time: k.time, value: self.apply(k.value, &self.keys[0].1) })
                .collect();
        }
        let base = list.keys.first().map(|k| k.value).unwrap_or([0.0; 4]);
        self.keys.iter().map(|(t, v)| Key { time: *t, value: self.apply(base, v) }).collect()
    }
}

/// Baked row of a property (`keyframeTexture`): colour and size, the ones the GPU reads.
fn baked_row(property: &str) -> Option<usize> {
    Some(match property {
        "ptxu_Size:m_whdMinKFP" => 9,
        "ptxu_Size:m_whdMaxKFP" => 10,
        "ptxu_Colour:m_rgbaMinKFP" => 13,
        "ptxu_Colour:m_rgbaMaxKFP" => 14,
        "ptxu_Colour:m_emissiveIntensityKFP" => 15,
        _ => return None,
    })
}

/// A keyframe list as the game stores it: per key the time, the inverse of the step to the next one and the value.
fn key_bytes(keys: &[Key]) -> Vec<u8> {
    let mut b = Vec::with_capacity(keys.len() * 32);
    for (i, k) in keys.iter().enumerate() {
        let step = keys.get(i + 1).map(|n| n.time - k.time).unwrap_or(0.0);
        let inv = if step != 0.0 { 1.0 / step } else { 0.0 };
        for f in [k.time, inv, 0.0, 0.0, k.value[0], k.value[1], k.value[2], k.value[3]] {
            b.extend(f.to_le_bytes());
        }
    }
    b
}

/// `prop` or `prop#N`.
fn parse_target(target: &str, spec: &str) -> Result<(String, Option<usize>)> {
    let Some((property, index)) = target.split_once('#') else { return Ok((target.to_owned(), None)) };
    let index = index.parse().map_err(|_| EditError(format!("bad index in '{spec}'")))?;
    Ok((property.to_owned(), Some(index)))
}

/// `v,v,v,v` or `time:v,v,v,v`.
fn parse_key(part: &str, spec: &str) -> Result<(f32, Vec<f32>)> {
    let (time, values) = match part.rsplit_once(':') {
        Some((t, v)) => (t.parse::<f32>().map_err(|_| EditError(format!("bad time in '{spec}'")))?, v),
        None => (0.0, part),
    };
    let values: std::result::Result<Vec<f32>, _> = values.split(',').map(|x| x.trim().parse::<f32>()).collect();
    Ok((time, values.map_err(|_| EditError(format!("bad value in '{spec}'")))?))
}

fn check_keys(keys: &[(f32, Vec<f32>)], spec: &str) -> Result<()> {
    let sizes = keys.iter().all(|(_, v)| (1..=4).contains(&v.len()));
    let rising = keys.windows(2).all(|w| w[0].0 < w[1].0);
    let inside = keys.iter().all(|(t, _)| (0.0..=1.0).contains(t));
    if sizes && rising && inside {
        return Ok(());
    }
    err(format!("1-4 values and rising times between 0 and 1 expected: {spec}"))
}

impl Ypt {
    /// Writes a keyframe list at `field` (a property structure): in place when the list does not grow, otherwise
    /// as a new array at the end of the virtual segment.
    pub fn write_keys(&mut self, field: usize, keys: &[Key]) -> Result<()> {
        let data = key_bytes(keys);
        let (n, cap) = (self.u16(field + 0x10) as usize, self.u16(field + 0x12) as usize);
        match self.ptr_at(field + 8) {
            // only the values move: times and steps stay as the game's tools wrote them unless they changed
            Some(at) if n > 0 && n == keys.len() => self.put(at, &data),
            Some(at) if n > 0 && keys.len() <= cap.min(n) => {
                self.put(at, &data);
                self.put_u16s(field + 0x10, keys.len() as u16, cap as u16);
            }
            _ => {
                let pos = align(self.v.len(), 16);
                self.v.resize(pos, 0);
                self.v.extend(data);
                self.put_ptr(field + 8, pos);
                self.put_u16s(field + 0x10, keys.len() as u16, keys.len() as u16);
            }
        }
        self.refresh();
        Ok(())
    }

    /// The baked `keyframeTexture` table (16 columns x 28 rows of half floats) of a particle rule, as its offset in
    /// the physical segment: the head of the rule points at the texture object (`+0x1f8` in the files seen). Rules
    /// without one (e.g. the dust of `scr_winter4`) have no baked table.
    pub fn baked_tables(&mut self, rule: usize) -> Vec<usize> {
        const VFT: [u8; 8] = [0xb0, 0x00, 0x91, 0x40, 0x01, 0, 0, 0];
        let mut out = Vec::new();
        for (_, t) in self.slots_in(rule, rule + Kind::Particles.head()) {
            if t >= PH || t + 0x40 > self.v.len() || self.v[t..t + 8] != VFT {
                continue;
            }
            let (w, h, depth) = (self.u16(t + 0x18), self.u16(t + 0x1a), self.u16(t + 0x1c));
            let name = self.ptr_at(t + 0x28).and_then(|n| self.string_at(n));
            let data = self.u64(t + 0x38);
            if (w, h, depth) == (16, 28, 1) && name.as_deref() == Some("keyframeTexture") && data >= PBASE {
                let off = (data - PBASE) as usize;
                if off + 16 * 28 * 8 <= self.p.len() && !out.contains(&off) {
                    out.push(off);
                }
            }
        }
        out
    }

    /// Sets a baked row (16 columns = life of the particle) to the curve `keys` (or multiplies it).
    pub fn write_baked_row(&mut self, table: usize, row: usize, keys: &[Key], mul: bool) {
        self.bake(table + row * 16 * 8, keys, 4, mul);
    }

    /// Writes the first `given` channels of the row that starts at `at`.
    fn bake(&mut self, at: usize, keys: &[Key], given: usize, mul: bool) {
        for col in 0..16 {
            let new = sample(keys, col as f32 / 15.0);
            for (i, &v) in new.iter().enumerate().take(given) {
                let half = at + col * 8 + 2 * i;
                let old = f16_to_f32(u16::from_le_bytes([self.p[half], self.p[half + 1]]));
                let v = if mul { old * v } else { v };
                self.p[half..half + 2].copy_from_slice(&f32_to_f16(v).to_le_bytes());
            }
        }
    }

    /// The edit written into every baked table of a particle rule.
    fn bake_edit(&mut self, rule: usize, row: usize, edit: &KeyEdit) {
        let keys: Vec<Key> = edit
            .keys
            .iter()
            .map(|(t, v)| Key { time: *t, value: std::array::from_fn(|i| v.get(i).copied().unwrap_or(0.0)) })
            .collect();
        let given = edit.keys.iter().map(|(_, v)| v.len()).max().unwrap_or(0);
        for table in self.baked_tables(rule) {
            self.bake(table + row * 16 * 8, &keys, given, edit.mul);
        }
    }

    pub(super) fn rule_lists(&self, kind: Kind, rule: usize) -> Result<Vec<KeyframeList>> {
        let res = self.to_resource();
        let model = ypt_model::parse(&res)?;
        let all = match kind {
            Kind::Emitters => model.emitters.into_iter().find(|e| e.ptr == BASE + rule as u64).map(|e| e.keyframes),
            Kind::Particles => model
                .particles
                .into_iter()
                .find(|p| p.ptr == BASE + rule as u64)
                .map(|p| p.behaviours.into_iter().flat_map(|b| b.keyframes).collect()),
            Kind::Effects => None,
        };
        all.ok_or_else(|| EditError("rule not found in the model".into()))
    }

    /// Applies a keyframe edit to a rule (emitter or particle): the key lists and, for colour and size, the baked
    /// rows the GPU uses. Returns the number of keys written.
    pub fn edit_keys(&mut self, kind: Kind, rule: usize, edit: &KeyEdit) -> Result<usize> {
        let prop = edit.property.as_str();
        if !prop.contains(':') {
            return err(format!("use the full property name (class:m_prop), e.g. ptxu_Colour:m_rgbaMinKFP: '{prop}'"));
        }
        // baked rows first: they are in the physical segment and need the table addresses of the unchanged graph
        if kind == Kind::Particles
            && let Some(row) = baked_row(prop)
        {
            self.bake_edit(rule, row, edit);
        }
        let mut lists: Vec<KeyframeList> =
            self.rule_lists(kind, rule)?.into_iter().filter(|l| l.name == prop).collect();
        if let Some(i) = edit.index {
            lists = lists.into_iter().nth(i).into_iter().collect();
        }
        if lists.is_empty() {
            return err(format!("no keyframe list for '{prop}'"));
        }
        let mut written = 0;
        for list in lists {
            let keys = edit.keys_for(&list);
            written += keys.len();
            self.write_keys((list.field - BASE) as usize, &keys)?;
        }
        Ok(written)
    }
}
