//! What the writers of path files ([`ynd`](super::ynd), [`ynv`](super::ynv)) and of the resources in
//! [`forms`](crate::forms) share: making sure that every byte of a file is understood, and reading the numbers of
//! their XML.

use std::str::FromStr;

use rage_core::bytes::LeRead;
use rage_resource::{Resource, ResourceError};
use roxmltree::Node;

pub(crate) fn bad(msg: impl Into<String>) -> ResourceError {
    ResourceError::Format(msg.into())
}

/// The bytes of a resource that were read. The others have to be zero: a file with more in it than its reader
/// knows must not be written anew.
pub(crate) struct Coverage<'a> {
    res: &'a Resource,
    seen: Vec<bool>,
}

impl<'a> Coverage<'a> {
    pub(crate) fn new(res: &'a Resource) -> Self {
        Self { res, seen: vec![false; res.system.len()] }
    }

    /// The `len` bytes at `at`, read once: two parts of a file in the same place would come apart when written.
    pub(crate) fn take(&mut self, at: u64, len: usize) -> Result<&'a [u8], ResourceError> {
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
    pub(crate) fn list(&mut self, at: u64, count: usize, size: usize) -> Result<&'a [u8], ResourceError> {
        if count == 0 {
            return if at == 0 { Ok(&[]) } else { Err(bad("a list without items has an address")) };
        }
        self.take(at, count.checked_mul(size).ok_or_else(|| bad("a list too long"))?)
    }

    /// The table of pages the root's `0x08` points at; the builder writes a new one.
    pub(crate) fn pages_info(&mut self, root: u64) -> Result<(), ResourceError> {
        let at = self.res.u64(root + 0x08)?;
        let pages = usize::from(self.res.u8(at + 8)?) + usize::from(self.res.u8(at + 9)?);
        self.take(at, 16 + 8 * pages).map(|_| ())
    }

    pub(crate) fn finish(self) -> Result<(), ResourceError> {
        let unknown = self.seen.iter().zip(&self.res.system).position(|(seen, b)| !seen && *b != 0);
        match unknown {
            Some(at) => Err(bad(format!("the file holds something unknown at {at:#x}, so it cannot be written"))),
            None if self.res.graphics.iter().any(|b| *b != 0) => Err(bad("the file holds unknown graphics data")),
            None => Ok(()),
        }
    }
}

/// The three numbers at `at`; what is no number has no text that gives it back.
pub(crate) fn position(bytes: &[u8], at: usize) -> Result<[f32; 3], ResourceError> {
    let number = |i: usize| bytes.f32_at(at + i * 4).filter(|v| v.is_finite());
    match (number(0), number(1), number(2)) {
        (Some(x), Some(y), Some(z)) => Ok([x, y, z]),
        _ => Err(bad("a position that is no number")),
    }
}

/// The only child element `name`.
pub(crate) fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Result<Node<'a, 'i>, ResourceError> {
    let mut found = node.children().filter(|n| n.tag_name().name() == name);
    match (found.next(), found.next()) {
        (Some(n), None) => Ok(n),
        _ => Err(bad(format!("<{}> needs one <{name}>", node.tag_name().name()))),
    }
}

/// The child elements, which all have to be called `name`.
pub(crate) fn items<'a, 'i: 'a>(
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
pub(crate) struct Fields<'a, 'i>(pub(super) Node<'a, 'i>);

impl Fields<'_, '_> {
    pub(crate) fn error(&self, name: &str, why: &str) -> ResourceError {
        let line = self.0.document().text_pos_at(self.0.range().start).row;
        bad(format!("line {line}: {name} of <{}> {why}", self.0.tag_name().name()))
    }

    /// Refuses attributes that are none of `names`: a misspelt one would be lost without a word.
    pub(crate) fn only(&self, names: &[&str]) -> Result<(), ResourceError> {
        match self.0.attributes().find(|a| !names.contains(&a.name())) {
            Some(a) => Err(self.error(a.name(), "is not known")),
            None => Ok(()),
        }
    }

    pub(crate) fn text(&self, name: &str) -> Result<&str, ResourceError> {
        self.0.attribute(name).map(str::trim).ok_or_else(|| self.error(name, "is missing"))
    }

    pub(crate) fn number<T: FromStr>(&self, name: &str) -> Result<T, ResourceError> {
        self.text(name)?.parse().map_err(|_| self.error(name, "is not a number that fits"))
    }

    /// A number in hexadecimal (`0x…`) or decimal.
    pub(crate) fn hash(&self, name: &str) -> Result<u32, ResourceError> {
        self.hashes::<1>(name).map(|[v]| v)
    }

    /// As many numbers as asked for, in hexadecimal (`0x…`) or decimal, separated by white space.
    pub(crate) fn hashes<const N: usize>(&self, name: &str) -> Result<[u32; N], ResourceError> {
        let number = |text: &str| match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
            Some(hex) => u32::from_str_radix(hex, 16).ok(),
            None => text.parse().ok(),
        };
        let words: Option<Vec<u32>> = self.text(name)?.split_whitespace().map(number).collect();
        let words = words.and_then(|w| <[u32; N]>::try_from(w).ok());
        words.ok_or_else(|| self.error(name, &format!("needs {N} whole number(s) of at most 32 bits")))
    }

    /// Numbers separated by white space: as many as asked for.
    pub(crate) fn list<T: FromStr + Copy + Default, const N: usize>(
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

    pub(crate) fn bytes<const N: usize>(&self, name: &str) -> Result<[u8; N], ResourceError> {
        self.list(name)
    }

    /// A finite number.
    pub(crate) fn float(&self, name: &str) -> Result<f32, ResourceError> {
        let value: f32 = self.number(name)?;
        if value.is_finite() { Ok(value) } else { Err(self.error(name, "is not a finite number")) }
    }

    /// The attributes `x`, `y` and `z`.
    pub(crate) fn position(&self) -> Result<[f32; 3], ResourceError> {
        Ok([self.float("x")?, self.float("y")?, self.float("z")?])
    }

    /// Numbers stored as whole ones of `per_unit` steps, rounded to the nearest.
    pub(crate) fn steps<T: TryFrom<i64>, const N: usize>(
        &self,
        name: &str,
        per_unit: f32,
    ) -> Result<[T; N], ResourceError> {
        let values: [f32; N] = self.list(name)?;
        let steps = values.map(|v| (v * per_unit).round());
        let whole: Vec<T> =
            steps.iter().filter(|v| v.is_finite()).filter_map(|v| T::try_from(*v as i64).ok()).collect();
        whole.try_into().map_err(|_| self.error(name, "has a number that does not fit"))
    }

    /// A coordinate stored as a 16-bit number of `per_metre` steps, rounded to the nearest.
    pub(crate) fn fixed(&self, name: &str, per_metre: f32) -> Result<i16, ResourceError> {
        let value: f32 = self.number(name)?;
        let steps = (value * per_metre).round();
        if !(f32::from(i16::MIN)..=f32::from(i16::MAX)).contains(&steps) {
            return Err(self.error(name, "lies outside the map"));
        }
        Ok(steps as i16)
    }
}
