//! Behaviours, shader variables and texture names of particle rules.

use super::*;

impl Ypt {
    /// Adds `name` to the texture name table of the root (`0x78` buckets, `0x80` bucket count, `0x88` entries): a
    /// rule that names a texture the table does not know is not drawn.
    pub fn register_texture(&mut self, name: &str) -> Result<bool> {
        let h = joaat(name);
        let (Some(bk), nb, n) = (self.ptr_at(0x78), self.u64(0x80), self.u64(0x88)) else {
            return err("the root has no texture name table");
        };
        if nb == 0 {
            return err("empty texture name table");
        }
        let slot = bk + 8 * (h as u64 % nb) as usize;
        let mut p = self.u64(slot);
        while p != 0 {
            let Some(o) = self.target(p) else { break };
            if self.u32(o) == h {
                return Ok(false);
            }
            p = self.u64(o + 0x10);
        }
        let pos = align(self.v.len(), 16);
        self.v.resize(pos, 0);
        let mut ent = [0u8; 0x20];
        ent[..4].copy_from_slice(&h.to_le_bytes());
        ent[0x10..0x18].copy_from_slice(&self.u64(slot).to_le_bytes());
        self.v.extend(ent);
        self.put_ptr(slot, pos);
        self.put(0x88, &(n + 1).to_le_bytes());
        self.refresh();
        Ok(true)
    }

    pub(super) fn set_behaviour_list(&mut self, rule: usize, list: u64, blocks: &[usize]) {
        let pos = align(self.v.len(), 16);
        self.v.resize(pos, 0);
        for &b in blocks {
            self.v.extend((BASE + b as u64).to_le_bytes());
        }
        self.v.resize(align(self.v.len() + 16, 16), 0);
        self.put_ptr(rule + list as usize, pos);
        self.put_u16s(rule + list as usize + 8, blocks.len() as u16, blocks.len() as u16);
        self.refresh();
    }

    /// Removes the behaviours of class `class` (e.g. `ptxu_Rotation`) from all lists of a particle rule.
    pub fn remove_behaviour(&mut self, rule: usize, class: &str) -> Result<usize> {
        let h = joaat(class);
        let mut done = 0;
        for list in ypt_model::BEHAVIOUR_LISTS {
            let Some(arr) = self.ptr_at(rule + list as usize) else { continue };
            let n = self.u16(rule + list as usize + 8) as usize;
            let all: Vec<usize> = (0..n).filter_map(|i| self.ptr_at(arr + 8 * i)).collect();
            let keep: Vec<usize> = all.iter().copied().filter(|&b| self.u32(b + 0x18) != h).collect();
            if keep.len() != all.len() {
                done += all.len() - keep.len();
                self.set_behaviour_list(rule, list, &keep);
            }
        }
        if done == 0 {
            return err(format!("behaviour {class} not present"));
        }
        Ok(done)
    }

    /// Sets a shader variable of a particle rule (vector kinds 2..=5) by name.
    pub fn set_shader_var(&mut self, rule: usize, name: &str, value: &[f32]) -> Result<()> {
        let h = joaat(name);
        let Some(arr) = self.ptr_at(rule + 0x220) else { return err("the rule has no shader variables") };
        for i in 0..self.u16(rule + 0x228) as usize {
            let Some(var) = self.ptr_at(arr + 8 * i) else { continue };
            if self.u32(var + 0x10) == h {
                let kind = self.u32(var + 0x14);
                if !(2..=5).contains(&kind) || value.len() > 4 {
                    return err(format!("shader variable '{name}' is not a vector of at most 4 values"));
                }
                for (k, f) in value.iter().enumerate() {
                    self.put(var + 0x20 + 4 * k, &f.to_le_bytes());
                }
                return Ok(());
            }
        }
        err(format!("shader variable '{name}' not found"))
    }

    /// Sets the shader technique of a particle rule (joaat of the name at `0x278`).
    pub fn set_technique(&mut self, rule: usize, technique: &str) {
        self.put(rule + 0x278, &joaat(technique).to_le_bytes());
    }
}
