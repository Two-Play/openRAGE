//! Red Dead Redemption 2 shader databases (`.fxdb`): the compiled shaders they hold.
//!
//! Each shader is a name (after a byte with its length) ending in `_Wrapped`, a NUL, one byte and a length, followed either by
//! the DXBC or SPIR-V code itself or by a 12-byte header (the length of the packed code at its
//! second word, the unpacked size at its third) and the code in Oodle blocks.

use std::borrow::Cow;

const SUFFIX: &[u8] = b"_Wrapped\0";
/// What the header of a packed shader starts with.
const PACKED: [u8; 4] = [0xE7, 0xDC, 0x08, 0x00];

/// A shader of a database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shader<'a> {
    /// Its position among the names of the database.
    pub index: usize,
    /// Its name, without the `_Wrapped` ending.
    pub name: &'a str,
    /// The bytes from the length on.
    body: &'a [u8],
}

impl<'a> Shader<'a> {
    /// A file name for the shader: its letters, digits and `_` (the last 80), and its index.
    pub fn file_stem(&self) -> String {
        let clean: String = self.name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        let stem = format!("{clean}_{}", self.index);
        stem[stem.len().saturating_sub(80)..].to_owned()
    }

    /// The compiled code, unpacked if it has to be; `None` if the entry is damaged or of
    /// another kind.
    pub fn code(&self) -> Option<Cow<'a, [u8]>> {
        let len = word(self.body, 0)?;
        let rest = self.body.get(4..)?;
        if rest.get(..4)? != PACKED {
            return rest.get(..len).map(Cow::Borrowed);
        }
        let size = word(rest, 8).filter(|&n| n as u64 <= crate::MAX_UNPACKED)?;
        let packed = rest.get(12..12usize.checked_add(len)?)?;
        crate::rpf8::oodle_decode(packed, size).ok().map(Cow::Owned)
    }
}

fn word(data: &[u8], at: usize) -> Option<usize> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    usize::try_from(u32::from_le_bytes(bytes.try_into().ok()?)).ok()
}

fn in_name(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b':'
}

/// Where the name ending at `end` starts. The byte before a name holds its length (with the
/// ending); it can look like a letter, so the longest run of letters is only the fallback.
fn name_start(data: &[u8], end: usize) -> usize {
    let run = data[..end].iter().rev().take_while(|&&b| in_name(b)).count();
    let counted = (3..=run)
        .rev()
        .find(|&len| end.checked_sub(len + 1).is_some_and(|at| usize::from(data[at]) == len + SUFFIX.len()));
    end - counted.unwrap_or(run)
}

/// The shaders of a database, in the order of the file.
pub fn shaders(data: &[u8]) -> Vec<Shader<'_>> {
    let mut found = Vec::new();
    let ends = data.windows(SUFFIX.len()).enumerate().filter(|(_, w)| *w == SUFFIX);
    for (end, _) in ends {
        let start = name_start(data, end);
        // one byte between the name and the length
        let Some(body) = data.get(end + SUFFIX.len() + 1..) else { continue };
        let Ok(name) = std::str::from_utf8(&data[start..end]) else { continue };
        if name.len() >= 3 {
            found.push(Shader { index: found.len(), name, body });
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(n: usize) -> [u8; 4] {
        u32::try_from(n).unwrap().to_le_bytes()
    }

    /// The length of the name, the name with its ending and the byte after it.
    fn named(name: &str) -> Vec<u8> {
        let len = u8::try_from(name.len() + SUFFIX.len()).unwrap();
        [&[len], name.as_bytes(), SUFFIX, &[0x32]].concat()
    }

    fn entry(name: &str, code: &[u8]) -> Vec<u8> {
        let mut out = named(name);
        out.extend(word(code.len()));
        out.extend(code);
        out
    }

    fn packed_entry(name: &str, code: &[u8]) -> Vec<u8> {
        // Oodle's "stored" block: a two-byte header and the bytes themselves.
        let block = [&[0xCC, 0x06], code].concat();
        let mut out = named(name);
        out.extend(word(block.len()));
        out.extend(PACKED);
        out.extend(word(block.len()));
        out.extend(word(code.len()));
        out.extend(block);
        out
    }

    #[test]
    fn plain_and_packed_shaders_are_read() {
        let data =
            [b"SGCD\0\0".to_vec(), entry("a:VS_one", b"DXBCplain"), packed_entry("PS_two", b"DXBCpacked")].concat();
        let found = shaders(&data);
        assert_eq!(found.iter().map(|s| (s.index, s.name)).collect::<Vec<_>>(), [(0, "a:VS_one"), (1, "PS_two")]);
        assert_eq!(found[0].code().unwrap().as_ref(), b"DXBCplain");
        assert_eq!(found[1].code().unwrap().as_ref(), b"DXBCpacked");
        assert_eq!(found[0].file_stem(), "aVS_one_0");
        // 56 letters and the ending make 65, the code of `A`
        let long = "y".repeat(56);
        assert_eq!(shaders(&entry(&long, b"DXBC"))[0].name, long);
    }

    #[test]
    fn a_cut_shader_gives_no_code_and_long_names_keep_their_end() {
        let data = entry(&"x".repeat(100), b"DXBCplain");
        let cut = shaders(&data[..data.len() - 1]);
        assert_eq!(cut[0].code(), None);
        assert_eq!(cut[0].file_stem(), format!("{}_0", "x".repeat(78)));
    }
}
