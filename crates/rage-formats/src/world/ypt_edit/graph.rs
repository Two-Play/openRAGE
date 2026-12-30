//! The graph of pointers in the file: the region and the block of every object.

use super::*;
use crate::world::ypt_model::DOMAINS;

/// Size of a domain up to the end of its five keyframe properties, `0x30` bytes each from `0x8`.
const DOMAIN_HEAD: usize = 0xF8;

impl Ypt {
    /// Recomputes pointers and regions after the bytes changed.
    pub fn refresh(&mut self) {
        self.ptrs.clear();
        for i in (0..self.v.len().saturating_sub(7)).step_by(8) {
            if let Some(t) = self.target(self.u64(i)) {
                self.ptrs.insert(i, t);
            }
        }
        self.inc.clear();
        for (&s, &t) in &self.ptrs {
            self.inc.entry(t).or_default().push(s);
        }
        let mut targets: Vec<usize> = self.inc.keys().copied().collect();
        targets.sort_unstable();
        self.vt = targets.iter().copied().filter(|&t| t < PH).collect();
        self.pt = targets.iter().copied().filter(|&t| t >= PH).collect();
        self.out.clear();
        let pairs: Vec<(usize, usize)> = self.ptrs.iter().map(|(&s, &t)| (s, t)).collect();
        for (s, t) in pairs {
            let r = self.region_start(s);
            self.out.entry(r).or_default().push((s, t));
        }
        self.blocks = None;
    }

    pub(super) fn region_start(&self, off: usize) -> usize {
        let i = self.vt.partition_point(|&x| x <= off);
        if i == 0 { 0 } else { self.vt[i - 1] }
    }

    pub(super) fn region(&self, t: usize) -> (usize, usize) {
        if t >= PH {
            let i = self.pt.partition_point(|&x| x < t);
            let end = if t - PH >= self.p0 { self.p.len() } else { self.p0 };
            return (t, self.pt.get(i + 1).copied().unwrap_or(PH + end));
        }
        let i = self.vt.partition_point(|&x| x < t);
        (t, self.vt.get(i + 1).copied().unwrap_or(self.v.len()))
    }

    pub(super) fn reachable(&self, roots: &BTreeSet<usize>) -> Vec<usize> {
        let mut seen = roots.clone();
        let mut st: Vec<usize> = roots.iter().copied().collect();
        while let Some(t) = st.pop() {
            for &(_, x) in self.out.get(&t).map(Vec::as_slice).unwrap_or(&[]) {
                if x < PH && seen.insert(x) {
                    st.push(x);
                }
            }
        }
        seen.into_iter().collect()
    }

    pub(super) fn kids(&self, lo: usize, hi: usize) -> HashSet<usize> {
        let i = self.vt.partition_point(|&x| x < lo);
        let j = self.vt.partition_point(|&x| x < hi);
        let mut out = HashSet::new();
        for r in &self.vt[i..j] {
            for &(_, x) in self.out.get(r).map(Vec::as_slice).unwrap_or(&[]) {
                if x < PH {
                    out.insert(self.region_start(x));
                }
            }
        }
        out
    }

    /// The blocks: their starts and their ends.
    pub(super) fn build_blocks(&self) -> (Vec<usize>, Vec<usize>) {
        // A block takes in members nothing points to, and only then is it known that what those point to is in
        // use as well: such targets are roots too, until none is outside of the blocks.
        let mut roots = BTreeSet::from([0usize]);
        let heads = self.heads();
        loop {
            let (starts, ends) = self.blocks_of(&self.reachable(&roots), &heads);
            let inside = |t: usize| {
                let i = starts.partition_point(|&x| x <= t);
                i > 0 && t < ends[i - 1]
            };
            let targets = starts.iter().zip(&ends).flat_map(|(&a, &b)| self.ptrs.range(a..b).map(|(_, &t)| t));
            let missed: Vec<usize> = targets.filter(|&t| t < PH && !inside(t)).collect();
            if missed.is_empty() {
                return (starts, ends);
            }
            roots.extend(missed);
        }
    }

    /// Where the head of each rule, and of each domain of an emitter, ends, by where it starts.
    fn heads(&self) -> HashMap<usize, usize> {
        let mut out = HashMap::new();
        for kind in [Kind::Effects, Kind::Emitters, Kind::Particles] {
            let Ok(d) = self.root_dict(kind) else { continue };
            for rule in self.dict_at(d).1 {
                out.insert(rule, (rule + kind.head()).min(self.v.len()));
                if kind == Kind::Emitters {
                    let domains = DOMAINS.iter().filter_map(|&at| self.ptr_at(rule + at as usize)).filter(|&t| t < PH);
                    out.extend(domains.map(|t| (t, (t + DOMAIN_HEAD).min(self.v.len()))));
                }
            }
        }
        out
    }

    /// The blocks that begin at the regions `rs`, those between them taken in where nothing else points to them.
    /// What has a head is whole up to its end: a neighbour, or the copy of one, can have pointers into it.
    fn blocks_of(&self, rs: &[usize], heads: &HashMap<usize, usize>) -> (Vec<usize>, Vec<usize>) {
        let (mut starts, mut ends, mut covered) = (Vec::new(), Vec::new(), 0usize);
        for (k, &a) in rs.iter().enumerate() {
            if a < covered {
                continue;
            }
            let head = heads.get(&a).copied().unwrap_or(a);
            let next = rs[k + 1..].iter().copied().find(|&x| x >= head || heads.contains_key(&x));
            let mut e = next.unwrap_or(self.v.len());
            let mut own = self.kids(a, e);
            while e < self.v.len() {
                let foreign = self
                    .inc
                    .get(&e)
                    .map(|slots| slots.iter().any(|&s| !((a..e).contains(&s) || own.contains(&self.region_start(s)))))
                    .unwrap_or(false);
                if foreign {
                    break;
                }
                let j = self.vt.partition_point(|&x| x <= e);
                let e2 = self.vt.get(j).copied().unwrap_or(self.v.len());
                own.extend(self.kids(e, e2));
                e = e2;
            }
            starts.push(a);
            ends.push(e);
            covered = e;
        }
        (starts, ends)
    }

    /// `(start, end)` of the block holding `t`.
    pub fn block(&mut self, t: usize) -> (usize, usize) {
        if t >= PH {
            return self.region(t);
        }
        if self.blocks.is_none() {
            self.blocks = Some(self.build_blocks());
        }
        let (starts, ends) = self.blocks.as_ref().unwrap();
        let i = starts.partition_point(|&x| x <= t);
        if i == 0 { (0, ends.first().copied().unwrap_or(self.v.len())) } else { (starts[i - 1], ends[i - 1]) }
    }

    /// Adds one pointer just written, instead of looking for all of them again.
    pub(super) fn track_ptr(&mut self, at: usize, target: usize) {
        self.ptrs.insert(at, target);
    }

    pub(super) fn slots_in(&self, a: usize, b: usize) -> Vec<(usize, usize)> {
        self.ptrs.range(a..b).map(|(&s, &t)| (s, t)).collect()
    }

    /// Block starts reachable from `roots` without going through `stop`.
    pub fn closure(&mut self, roots: &[usize], stop: &HashSet<usize>) -> Vec<usize> {
        let mut st: Vec<usize> = roots.iter().map(|&r| self.block(r).0).collect();
        let stop: HashSet<usize> = stop.iter().map(|&x| self.block(x).0).collect();
        let (mut seen, mut done) = (Vec::new(), HashSet::new());
        while let Some(t) = st.pop() {
            if done.contains(&t) || stop.contains(&t) {
                continue;
            }
            done.insert(t);
            seen.push(t);
            if t >= PH {
                continue;
            }
            let (a, b) = self.block(t);
            for (_, x) in self.slots_in(a, b) {
                st.push(self.block(x).0);
            }
        }
        seen
    }
}
