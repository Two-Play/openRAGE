//! What a file is by its content, for those whose name does not say it: Red Dead Redemption 2 has thousands of
//! files of which only the hash of the name is known, and no extension.

use std::borrow::Cow;

/// How files start, and their extension.
const STARTS: [(&[u8], &str); 14] = [
    (b"ADAT", "awc"),
    (b"BIK", "bik"),
    (b"KB2", "bk2"),
    (b"\xFF\xD8\xFF", "jpg"),
    (b"\x89PNG\r\n\x1A\n", "png"),
    (b"DDS ", "dds"),
    (b"GFX", "gfx"),
    (b"CFX", "gfx"),
    (b"SGD1", "fxdb"),
    (b"MoVE", "mrf"),
    (b"2TXG", "gxt2"),
    (b"PSIN", "ymt"),
    (b"RBF0", "ymt"),
    (b"RPF8", "rpf"),
];

/// How much of a file has to be text for it to be one.
pub const LOOKED_AT: usize = 4096;

/// The extension a file with this content has; `None` if it is not known.
pub fn extension(data: &[u8]) -> Option<&'static str> {
    let known = STARTS.iter().find(|(start, _)| data.starts_with(start)).map(|(_, extension)| *extension);
    known.or_else(|| text_extension(data))
}

/// `xml`, `sps` (a shader preset, which starts by naming its shader) or `txt` if this is text.
fn text_extension(data: &[u8]) -> Option<&'static str> {
    let data = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
    let start = &data[..data.len().min(LOOKED_AT)];
    let printed = |b: &u8| matches!(b, b'\t' | b'\n' | b'\r' | b' '..=b'~');
    let others = start.iter().filter(|b| !printed(b)).count();
    // Letters of other languages are allowed, what no text has is not.
    let control = start.iter().any(|b| *b < b' ' && !printed(b));
    if start.is_empty() || control || others * 10 > start.len() {
        return None;
    }
    let start = start.trim_ascii_start();
    Some(match start {
        [b'<', ..] => "xml",
        _ if start.starts_with(b"shader ") => "sps",
        _ => "txt",
    })
}

/// The shader that a shader preset names at its start.
pub fn preset_shader(data: &[u8]) -> Option<&str> {
    let line = data.trim_ascii_start().strip_prefix(b"shader ")?.split(|b| b.is_ascii_whitespace()).next()?;
    let word = |b: &u8| b.is_ascii_alphanumeric() || *b == b'_';
    std::str::from_utf8(line).ok().filter(|name| !name.is_empty() && name.bytes().all(|b| word(&b)))
}

/// `name` with the extension its content gives it, if it has none itself.
pub fn named<'a>(name: &'a str, data: &[u8]) -> Cow<'a, str> {
    let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
    match extension(data).filter(|_| !file.contains('.')) {
        Some(extension) => format!("{name}.{extension}").into(),
        None => name.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_recognised_by_their_start() {
        for (data, expected) in [
            (&b"ADAT\x01\x00"[..], Some("awc")),
            (b"KB2j\xA0", Some("bk2")),
            (b"\xFF\xD8\xFF\xE1", Some("jpg")),
            (b"MoVE\x0B\x00\x00\x00", Some("mrf")),
            (b"\xEF\xBB\xBF<?xml version=\"1.0\"?>", Some("xml")),
            (b"\r\n <a/>", Some("xml")),
            (b"shader vehicle_generic\r\n", Some("sps")),
            (b"shaders of the game", Some("txt")),
            ("Zürich, a text with an umlaut".as_bytes(), Some("txt")),
            (b"vkp2\xC5\x00\x00\x00", None),
            (b"\x0E\x00\x00\x00,\x16", None),
            (b"\xFF\x07Q\x9Ah\x87-\xB3", None),
            (b"", None),
        ] {
            assert_eq!(extension(data), expected, "{data:?}");
        }
    }

    #[test]
    fn a_preset_names_its_shader() {
        assert_eq!(preset_shader(b"shader glass_pv\r\ndrawbucket {"), Some("glass_pv"));
        for other in [&b"shader "[..], b"shader ../x\r\n", b"shaders a", b"<shader a>"] {
            assert_eq!(preset_shader(other), None);
        }
    }

    #[test]
    fn only_a_name_without_an_extension_gets_one() {
        assert_eq!(named("a.rpf/hash/0004C7B9", b"<a/>"), "a.rpf/hash/0004C7B9.xml");
        assert_eq!(named("a.rpf/b.meta", b"<a/>"), "a.rpf/b.meta");
        assert_eq!(named("a.rpf/_manifest", b"\x01\x02"), "a.rpf/_manifest");
    }
}
