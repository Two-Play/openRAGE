//! What the writers of GTA V's path files ([`ynd`](super::ynd), [`ynv`](super::ynv)) share: making sure that
//! every byte of a file is understood, and reading the numbers of their XML.

use std::str::FromStr;

use rage_resource::{Resource, ResourceError};
use roxmltree::Node;

pub(super) fn bad(msg: impl Into<String>) -> ResourceError {
    ResourceError::Format(msg.into())
}

/// The bytes of a resource that were read. The others have to be zero: a file with more in it than its reader
/// knows must not be written anew.
pub(super) struct Coverage<'a> {
    res: &'a Resource,
    seen: Vec<bool>,
}

impl<'a> Coverage<'a> {
    pub(super) fn new(res: &'a Resource) -> Self {
        Self { res, seen: vec![false; res.system.len()] }
    }

    /// The `len` bytes at `at`, read once: two parts of a file in the same place would come apart when written.
    pub(super) fn take(&mut self, at: u64, len: usize) -> Result<&'a [u8], ResourceError> {
        let bytes = self.res.bytes(at, len)?;
        let start = at.wrapping_sub(Resource::ROOT) as usize;
        let seen = self.seen.get_mut(start..start + len).ok_or(ResourceError::BadPointer(at))?;
        if seen.contains(&true) {
            return Err(bad("two parts of the file share the same place"));
        }
        seen.fill(true);
        Ok(bytes)
    }

    /// A list of `count` items of `size` bytes; none has the address 0.
    pub(super) fn list(&mut self, at: u64, count: usize, size: usize) -> Result<&'a [u8], ResourceError> {
        if count == 0 {
            return if at == 0 { Ok(&[]) } else { Err(bad("a list without items has an address")) };
        }
        self.take(at, count.checked_mul(size).ok_or_else(|| bad("a list too long"))?)
    }

    /// The table of pages the root's `0x08` points at; the builder writes a new one.
    pub(super) fn pages_info(&mut self, root: u64) -> Result<(), ResourceError> {
        let at = self.res.u64(root + 0x08)?;
        let pages = usize::from(self.res.u8(at + 8)?) + usize::from(self.res.u8(at + 9)?);
        self.take(at, 16 + 8 * pages).map(|_| ())
    }

    pub(super) fn finish(self) -> Result<(), ResourceError> {
        let unknown = self.seen.iter().zip(&self.res.system).position(|(seen, b)| !seen && *b != 0);
        match unknown {
            Some(at) => Err(bad(format!("the file holds something unknown at {at:#x}, so it cannot be written"))),
            None if self.res.graphics.iter().any(|b| *b != 0) => Err(bad("the file holds unknown graphics data")),
            None => Ok(()),
        }
    }
}

/// The only child element `name`.
pub(super) fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Result<Node<'a, 'i>, ResourceError> {
    let mut found = node.children().filter(|n| n.tag_name().name() == name);
    match (found.next(), found.next()) {
        (Some(n), None) => Ok(n),
        _ => Err(bad(format!("<{}> needs one <{name}>", node.tag_name().name()))),
    }
}

/// The child elements, which all have to be called `name`.
pub(super) fn items<'a, 'i: 'a>(
    node: Node<'a, 'i>,
    name: &str,
) -> Result<impl Iterator<Item = Node<'a, 'i>> + use<'a, 'i>, ResourceError> {
    match node.children().find(|n| n.is_element() && n.tag_name().name() != name) {
        Some(other) => {
            Err(bad(format!("<{}> in <{}>, where only <{name}> goes", other.tag_name().name(), node.tag_name().name())))
        }
        None => Ok(node.children().filter(Node::is_element)),
    }
}

/// The attributes of an element.
pub(super) struct Fields<'a, 'i>(pub(super) Node<'a, 'i>);

impl Fields<'_, '_> {
    pub(super) fn error(&self, name: &str, why: &str) -> ResourceError {
        let line = self.0.document().text_pos_at(self.0.range().start).row;
        bad(format!("line {line}: {name} of <{}> {why}", self.0.tag_name().name()))
    }

    /// Refuses attributes that are none of `names`: a misspelt one would be lost without a word.
    pub(super) fn only(&self, names: &[&str]) -> Result<(), ResourceError> {
        match self.0.attributes().find(|a| !names.contains(&a.name())) {
            Some(a) => Err(self.error(a.name(), "is not known")),
            None => Ok(()),
        }
    }

    pub(super) fn text(&self, name: &str) -> Result<&str, ResourceError> {
        self.0.attribute(name).map(str::trim).ok_or_else(|| self.error(name, "is missing"))
    }

    pub(super) fn number<T: FromStr>(&self, name: &str) -> Result<T, ResourceError> {
        self.text(name)?.parse().map_err(|_| self.error(name, "is not a number that fits"))
    }

    /// A number in hexadecimal (`0x…`) or decimal.
    pub(super) fn hash(&self, name: &str) -> Result<u32, ResourceError> {
        self.hashes::<1>(name).map(|[v]| v)
    }

    /// As many numbers as asked for, in hexadecimal (`0x…`) or decimal, separated by white space.
    pub(super) fn hashes<const N: usize>(&self, name: &str) -> Result<[u32; N], ResourceError> {
        let number = |text: &str| match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
            Some(hex) => u32::from_str_radix(hex, 16).ok(),
            None => text.parse().ok(),
        };
        let words: Option<Vec<u32>> = self.text(name)?.split_whitespace().map(number).collect();
        let words = words.and_then(|w| <[u32; N]>::try_from(w).ok());
        words.ok_or_else(|| self.error(name, &format!("needs {N} whole number(s) of at most 32 bits")))
    }

    /// Numbers separated by white space: as many as asked for.
    pub(super) fn list<T: FromStr + Copy + Default, const N: usize>(
        &self,
        name: &str,
    ) -> Result<[T; N], ResourceError> {
        let mut out = [T::default(); N];
        let words: Vec<&str> = self.text(name)?.split_whitespace().collect();
        if words.len() != N {
            return Err(self.error(name, &format!("needs {N} numbers")));
        }
        for (slot, word) in out.iter_mut().zip(words) {
            *slot = word.parse().map_err(|_| self.error(name, "has a number that does not fit"))?;
        }
        Ok(out)
    }

    pub(super) fn bytes<const N: usize>(&self, name: &str) -> Result<[u8; N], ResourceError> {
        self.list(name)
    }

    /// A coordinate stored as a 16-bit number of `per_metre` steps, rounded to the nearest.
    pub(super) fn fixed(&self, name: &str, per_metre: f32) -> Result<i16, ResourceError> {
        let value: f32 = self.number(name)?;
        let steps = (value * per_metre).round();
        if !(f32::from(i16::MIN)..=f32::from(i16::MAX)).contains(&steps) {
            return Err(self.error(name, "lies outside the map"));
        }
        Ok(steps as i16)
    }
}
