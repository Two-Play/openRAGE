//! The numbers of a glTF file: buffers, views and accessors.

use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;

use super::{index, item, list};

/// Most bytes the buffers of a file may have in all.
const MAX_BUFFERS: u64 = 1 << 30;

pub(super) struct Buffers<'a> {
    doc: &'a Value,
    data: Vec<std::borrow::Cow<'a, [u8]>>,
}

/// The values of an accessor as they lie in the file.
struct Values<'a> {
    /// The bytes from the first value on; `None`: all are 0.
    bytes: Option<&'a [u8]>,
    stride: usize,
    component: u64,
    normalized: bool,
}

/// How many bytes a component has.
fn size_of(component: u64) -> Result<usize> {
    Ok(match component {
        5120 | 5121 => 1,
        5122 | 5123 => 2,
        5125 | 5126 => 4,
        other => bail!("numbers of unknown kind {other}"),
    })
}

/// How many components a value of this kind has.
fn width_of(kind: &str) -> Result<usize> {
    Ok(match kind {
        "SCALAR" => 1,
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" | "MAT2" => 4,
        "MAT3" => 9,
        "MAT4" => 16,
        other => bail!("values of unknown kind {other:?}"),
    })
}

/// A size or offset of the file (0 if it is not there).
fn number(value: &Value) -> Result<usize> {
    Ok(index(value)?.unwrap_or(0))
}

impl<'a> Buffers<'a> {
    pub(super) fn new(doc: &'a Value, dir: &Path, bin: Option<&'a [u8]>) -> Result<Self> {
        let mut data = Vec::new();
        let mut total = 0u64;
        for (i, b) in list(doc, "buffers").iter().enumerate() {
            let bytes = match b["uri"].as_str() {
                Some(uri) => std::borrow::Cow::Owned(read_uri(uri, dir).with_context(|| format!("buffer {i}"))?),
                None if i == 0 => std::borrow::Cow::Borrowed(bin.context("the file has no binary data")?),
                None => bail!("buffer {i} says not where it is"),
            };
            let len = number(&b["byteLength"])?;
            ensure!(len <= bytes.len(), "buffer {i} has {} bytes instead of {len}", bytes.len());
            total += bytes.len() as u64;
            ensure!(total <= MAX_BUFFERS, "the file's buffers are larger than 1 GB");
            data.push(bytes);
        }
        Ok(Self { doc, data })
    }

    /// The bytes of a buffer view, and its stride (0: its values follow each other).
    pub(super) fn view(&self, view: usize) -> Result<(&[u8], usize)> {
        let v = item(self.doc, "bufferViews", view)?;
        let buffer = index(&v["buffer"])?.context("a view of no buffer")?;
        let bytes = self.data.get(buffer).with_context(|| format!("the file has no buffer {buffer}"))?;
        let (at, len) = (number(&v["byteOffset"])?, number(&v["byteLength"])?);
        let end = at.checked_add(len).filter(|&e| e <= bytes.len());
        let end = end.with_context(|| format!("view {view} lies outside its buffer"))?;
        Ok((&bytes[at..end], number(&v["byteStride"])?))
    }

    pub(super) fn count(&self, accessor: usize) -> Result<usize> {
        number(&item(self.doc, "accessors", accessor)?["count"])
    }

    /// The `count` values of an accessor, each `width` numbers.
    fn values(&self, accessor: usize, width: usize, count: usize) -> Result<Values<'_>> {
        let a = item(self.doc, "accessors", accessor)?;
        let of = || format!("accessor {accessor}");
        ensure!(a["sparse"].is_null(), "{}: sparse values cannot be read", of());
        let kind = width_of(a["type"].as_str().unwrap_or(""))?;
        ensure!(kind == width, "{} has values of {kind} numbers instead of {width}", of());
        ensure!(number(&a["count"])? >= count, "{} has too few values", of());
        let component = a["componentType"].as_u64().unwrap_or(0);
        let size = size_of(component)? * width;
        let normalized = a["normalized"].as_bool().unwrap_or(false);
        let Some(view) = index(&a["bufferView"])? else {
            return Ok(Values { bytes: None, stride: size, component, normalized });
        };
        let (bytes, stride) = self.view(view)?;
        let stride = if stride == 0 { size } else { stride };
        ensure!(stride >= size, "{}: its values overlap", of());
        let at = number(&a["byteOffset"])?;
        let bytes = bytes.get(at..).with_context(|| format!("{} lies outside its view", of()))?;
        // The last value does not fill its stride.
        let needed = count.checked_sub(1).map(|n| n.checked_mul(stride).and_then(|n| n.checked_add(size)));
        ensure!(needed.is_none_or(|n| n.is_some_and(|n| n <= bytes.len())), "{} lies outside its view", of());
        Ok(Values { bytes: Some(bytes), stride, component, normalized })
    }

    pub(super) fn floats<const N: usize>(&self, accessor: usize, count: usize) -> Result<Vec<[f32; N]>> {
        let v = self.values(accessor, N, count)?;
        Ok((0..count).map(|i| std::array::from_fn(|k| v.float(i, k))).collect())
    }

    /// Whether a colour accessor has the fourth number.
    pub(super) fn has_alpha(&self, accessor: usize) -> Result<bool> {
        Ok(item(self.doc, "accessors", accessor)?["type"] != "VEC3")
    }

    /// Colours of three or four numbers; without the fourth they are opaque.
    pub(super) fn colours(&self, accessor: usize, count: usize) -> Result<Vec<[f32; 4]>> {
        if item(self.doc, "accessors", accessor)?["type"] == "VEC3" {
            return Ok(self.floats::<3>(accessor, count)?.into_iter().map(|[r, g, b]| [r, g, b, 1.0]).collect());
        }
        self.floats::<4>(accessor, count)
    }

    pub(super) fn joints(&self, accessor: usize, count: usize) -> Result<Vec<[u16; 4]>> {
        let v = self.values(accessor, 4, count)?;
        ensure!(matches!(v.component, 5121 | 5123), "joints are no whole numbers");
        Ok((0..count).map(|i| std::array::from_fn(|k| v.whole(i, k) as u16)).collect())
    }

    /// The corners of a primitive with `vertices` vertices.
    pub(super) fn indices(&self, accessor: usize, vertices: usize) -> Result<Vec<u32>> {
        let count = self.count(accessor)?;
        ensure!(count <= super::MAX_CORNERS, "a mesh has more than {} triangles", super::MAX_CORNERS / 3);
        let v = self.values(accessor, 1, count)?;
        ensure!(matches!(v.component, 5121 | 5123 | 5125), "a mesh's corners are no whole numbers");
        let out: Vec<u32> = (0..count).map(|i| v.whole(i, 0)).collect();
        ensure!(out.iter().all(|&i| (i as usize) < vertices), "a triangle points at a missing vertex");
        Ok(out)
    }
}

impl Values<'_> {
    /// Component `k` of value `i` (checked to be there by [`Buffers::values`]).
    fn at<const S: usize>(&self, i: usize, k: usize) -> [u8; S] {
        let at = i * self.stride + k * S;
        let bytes = self.bytes.and_then(|b| b.get(at..at + S));
        bytes.and_then(|b| b.try_into().ok()).unwrap_or([0; S])
    }

    fn whole(&self, i: usize, k: usize) -> u32 {
        match self.component {
            5120 | 5121 => self.at::<1>(i, k)[0].into(),
            5122 | 5123 => u16::from_le_bytes(self.at(i, k)).into(),
            _ => u32::from_le_bytes(self.at(i, k)),
        }
    }

    fn float(&self, i: usize, k: usize) -> f32 {
        let (value, full) = match self.component {
            5126 => return f32::from_le_bytes(self.at(i, k)),
            5120 => (f32::from(i8::from_le_bytes(self.at(i, k))), 127.0),
            5122 => (f32::from(i16::from_le_bytes(self.at(i, k))), 32767.0),
            5121 => (self.whole(i, k) as f32, 255.0),
            5123 => (self.whole(i, k) as f32, 65535.0),
            _ => (self.whole(i, k) as f32, u32::MAX as f32),
        };
        if self.normalized { (value / full).max(-1.0) } else { value }
    }
}

/// The bytes behind a URI: written into it, or in a file next to the glTF file.
pub(super) fn read_uri(uri: &str, dir: &Path) -> Result<Vec<u8>> {
    if let Some(rest) = uri.strip_prefix("data:") {
        let (kind, data) = rest.split_once(',').context("data without a beginning")?;
        ensure!(kind.ends_with(";base64"), "data that is not base64");
        return base64(data).context("damaged base64 data");
    }
    let path = dir.join(beside(uri)?);
    let meta = std::fs::metadata(&path).with_context(|| format!("opening {}", path.display()))?;
    ensure!(meta.is_file() && meta.len() <= MAX_BUFFERS, "{} is no file of at most 1 GB", path.display());
    std::fs::read(&path).with_context(|| format!("reading {}", path.display()))
}

/// The path a URI names, below the glTF file's folder: a file from elsewhere must not read others.
pub(super) fn beside(uri: &str) -> Result<PathBuf> {
    let name = percent_decoded(uri).with_context(|| format!("{uri:?} is no file name"))?;
    let refused = || format!("{name:?} is not a file next to the model");
    ensure!(!name.is_empty() && !name.contains([':', '\\', '\0']), refused());
    let path = PathBuf::from(&name);
    ensure!(path.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir)), refused());
    Ok(path)
}

fn percent_decoded(text: &str) -> Option<String> {
    let mut out = Vec::new();
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        if b != b'%' {
            out.push(b);
            continue;
        }
        let digit = |b: Option<u8>| char::from(b?).to_digit(16);
        out.push((digit(bytes.next())? * 16 + digit(bytes.next())?) as u8);
    }
    String::from_utf8(out).ok()
}

pub(super) fn base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut have) = (0u32, 0);
    for c in text.trim_end_matches('=').bytes() {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(value);
        have += 6;
        if have >= 8 {
            have -= 8;
            out.push((bits >> have) as u8);
            bits &= (1 << have) - 1;
        }
    }
    Some(out)
}
