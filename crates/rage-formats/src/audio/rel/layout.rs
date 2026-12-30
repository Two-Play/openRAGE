//! The table of entry layouts, `layouts.txt`.

use std::collections::HashMap;
use std::sync::OnceLock;

use super::Kind;

const TABLE: &str = include_str!("layouts.txt");

/// One number of an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Number {
    Unsigned(usize),
    Signed(usize),
    /// Flags, written in hexadecimal.
    Hex(usize),
    Float,
    /// The hash of a name.
    Hash,
    /// The hash of another entry, listed in the file's table of those.
    Entry,
    /// The hash of a wave pack, listed likewise.
    Pack,
}

impl Number {
    /// How many bytes it takes.
    pub fn size(self) -> usize {
        match self {
            Number::Unsigned(n) | Number::Signed(n) | Number::Hex(n) => n,
            Number::Float | Number::Hash | Number::Entry | Number::Pack => 4,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum What {
    Number(Number),
    /// Text with its length in a byte before it, or in a fixed room.
    Text(Option<usize>),
    /// A count of `count` bytes, then the items, from a multiple of four on if `aligned`.
    List {
        count: usize,
        aligned: bool,
        of: Vec<Field>,
    },
    Array {
        len: usize,
        of: Vec<Field>,
    },
    /// The length of the blob of the same name.
    Length,
    Blob,
    /// Zeros up to a multiple of this.
    Align(usize),
    /// The entries of older files end here.
    End,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Field {
    /// Empty for the items of a plain list.
    pub name: String,
    pub what: What,
}

/// The fields of one entry type.
#[derive(Debug)]
pub(super) struct Layout {
    pub key: usize,
    /// `None` if not known.
    pub name: Option<&'static str>,
    pub fields: Vec<Field>,
}

fn what(kind: &str, of: Vec<Field>) -> Option<What> {
    let digits = kind.find(|c: char| c.is_ascii_digit()).unwrap_or(kind.len());
    let (word, size) = kind.split_at(digits);
    let (size, aligned) = size.strip_suffix("a4").map_or((size, false), |s| (s, true));
    let size: usize = size.parse().unwrap_or(0);
    Some(match word {
        "u" => What::Number(Number::Unsigned(size / 8)),
        "i" => What::Number(Number::Signed(size / 8)),
        "x" => What::Number(Number::Hex(size / 8)),
        "f" => What::Number(Number::Float),
        "hash" => What::Number(Number::Hash),
        "ref" => What::Number(Number::Entry),
        "pack" => What::Number(Number::Pack),
        "text" => What::Text((size != 8).then_some(size)),
        "list" => What::List { count: size / 8, aligned, of },
        "array" => What::Array { len: size, of },
        "len" => What::Length,
        "blob" => What::Blob,
        "align" => What::Align(size),
        "end" => What::End,
        _ => return None,
    })
}

/// `_24` as `Unnamed24`.
fn field_name(name: &str) -> String {
    name.strip_prefix('_').map_or_else(|| name.to_owned(), |at| format!("Unnamed{at}"))
}

type Lines = std::iter::Peekable<std::vec::IntoIter<(usize, Vec<&'static str>)>>;

/// The fields at `depth` and deeper that come next.
fn fields(lines: &mut Lines, depth: usize) -> Option<Vec<Field>> {
    let mut out = Vec::new();
    while let Some((_, words)) = lines.next_if(|(d, _)| *d == depth) {
        let deeper = fields(lines, depth + 1)?;
        let of = match words.get(2) {
            Some(kind) => vec![Field { name: String::new(), what: what(kind, Vec::new())? }],
            None => deeper,
        };
        out.push(Field { name: field_name(words.get(1).unwrap_or(&"")), what: what(words[0], of)? });
    }
    Some(out)
}

type Sections = HashMap<&'static str, Vec<Layout>>;

fn parse(table: &'static str) -> Option<Sections> {
    let depth = |line: &str| (line.len() - line.trim_start().len()) / 2;
    let lines = table.lines().filter(|l| !l.is_empty() && !l.starts_with('#'));
    let lines: Vec<_> = lines.map(|l| (depth(l), l.split_whitespace().collect::<Vec<_>>())).collect();
    let mut lines = lines.into_iter().peekable();
    let mut sections = Sections::new();
    let mut section = "";
    while let Some((_, words)) = lines.next() {
        match words[..] {
            [name] => section = name,
            [key, name] => {
                let layout = Layout {
                    key: key.parse().ok()?,
                    name: (name != "_").then_some(name),
                    fields: fields(&mut lines, 1)?,
                };
                sections.entry(section).or_default().push(layout);
            }
            _ => return None,
        }
    }
    Some(sections)
}

fn section(kind: Kind) -> &'static [Layout] {
    static SECTIONS: OnceLock<Sections> = OnceLock::new();
    let name = match kind {
        Kind::Config => "config",
        Kind::Speech => "speech",
        Kind::Synth => "synth",
        Kind::Mixer => "mixer",
        Kind::Curves => "curves",
        Kind::Categories => "categories",
        Kind::Sounds => "sounds",
        Kind::Game => "game",
    };
    SECTIONS.get_or_init(|| parse(TABLE).unwrap_or_default()).get(name).map_or(&[], Vec::as_slice)
}

/// The layout of the entries with this type byte (in speech files: this length).
pub(super) fn of(kind: Kind, key: usize) -> Option<&'static Layout> {
    section(kind).iter().find(|l| l.key == key)
}

/// The layout of the entry type called `name`.
pub(super) fn named(kind: Kind, name: &str) -> Option<&'static Layout> {
    section(kind).iter().find(|l| l.name == Some(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_whole_table_is_read() {
        let sections = parse(TABLE).unwrap();
        assert_eq!(sections.len(), 8);
        for (section, layouts) in sections {
            let mut keys: Vec<_> = layouts.iter().map(|l| l.key).collect();
            let count = keys.len();
            keys.sort_unstable();
            keys.dedup();
            assert_eq!(keys.len(), count, "{section}: a type is there twice");
            for l in layouts {
                let names: Vec<_> = l.fields.iter().filter(|f| !matches!(f.what, What::Length)).collect();
                let twice = |f: &&&Field| !f.name.is_empty() && names.iter().filter(|g| g.name == f.name).count() > 1;
                assert_eq!(names.iter().find(twice), None, "{section} {}", l.key);
            }
        }
    }

    #[test]
    fn nested_lists_keep_their_depth() {
        let random = named(Kind::Sounds, "RandomizedSound").unwrap();
        let names: Vec<_> = random.fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["HistoryIndex", "History", "Sounds"]);
        let What::List { count: 1, aligned: false, of } = &random.fields[2].what else { panic!("{random:?}") };
        assert_eq!(of[0], Field { name: "Sound".into(), what: What::Number(Number::Entry) });
        assert_eq!(of[1], Field { name: "Weight".into(), what: What::Number(Number::Float) });
    }
}
