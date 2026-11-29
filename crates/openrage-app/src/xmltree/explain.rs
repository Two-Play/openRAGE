//! What the values of metadata mean: names behind `hash_XXXXXXXX`, the bits
//! of flags, units where a field's name makes them certain, and the files of
//! the game a value names.
//!
//! Nothing here replaces a value silently: a resolved name keeps its hash in
//! the note, a unit or a list of bits is an addition to the value.

/// Turns hashes back into names. The window passes the real lookup (the names
/// the app knows); tests pass a stub.
pub trait Names {
    fn name(&self, hash: u32) -> Option<String>;
}

impl<F: Fn(u32) -> Option<String>> Names for F {
    fn name(&self, hash: u32) -> Option<String> {
        self(hash)
    }
}

/// The hash of `hash_1A2B3C4D` (exactly eight hex digits).
pub fn hash_of(text: &str) -> Option<u32> {
    let hex = text.strip_prefix("hash_")?;
    if hex.len() != 8 {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}

/// Puts the name behind every `hash_XXXXXXXX` of `text` in front of it:
/// `CEntityDef #1 · hash_1A2B3C4D` → `CEntityDef #1 · tree (hash_1A2B3C4D)`.
pub fn resolve_text(text: &str, names: &dyn Names) -> String {
    if !text.contains("hash_") {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len() + 16);
    let mut rest = text;
    while let Some(at) = rest.find("hash_") {
        out.push_str(&rest[..at]);
        let candidate = rest[at..].get(..13).unwrap_or(&rest[at..]);
        let ends_word = !rest[at + candidate.len()..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
        match hash_of(candidate).filter(|_| ends_word).and_then(|h| names.name(h)) {
            Some(name) => out.push_str(&format!("{name} ({candidate})")),
            None => out.push_str(candidate),
        }
        rest = &rest[at + candidate.len()..];
    }
    out.push_str(rest);
    out
}

/// What kind of file a value names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LinkKind {
    /// A model (drawable or fragment) an archetype or entity stands for.
    Model,
    TextureDictionary,
    ClipDictionary,
    DrawableDictionary,
    /// Collisions (`.ybn`).
    PhysicsDictionary,
    /// Another map file (`.ymap`).
    Map,
    /// An archetype file (`.ytyp`).
    Archetypes,
    /// A sound: there is no file of that name, only a search.
    Audio,
}

impl LinkKind {
    /// How the window names it ("Open model").
    pub fn label(self) -> &'static str {
        match self {
            Self::Model => "model",
            Self::TextureDictionary => "texture dictionary",
            Self::ClipDictionary => "clip dictionary",
            Self::DrawableDictionary => "drawable dictionary",
            Self::PhysicsDictionary => "collisions",
            Self::Map => "map",
            Self::Archetypes => "archetype file",
            Self::Audio => "sound",
        }
    }

    /// The file extensions it may have, for GTA V and RDR2 (`.y…`), GTA IV
    /// (`.w…`) and GTA VI (`.#…`), most likely first.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Model => &[".ydr", ".yft", ".wdr", ".wft", ".#dr", ".#ft"],
            Self::TextureDictionary => &[".ytd", ".wtd", ".#td"],
            Self::ClipDictionary => &[".ycd", ".#cd"],
            Self::DrawableDictionary => &[".ydd", ".wdd", ".#dd"],
            Self::PhysicsDictionary => &[".ybn", ".wbn", ".#bn"],
            Self::Map => &[".ymap", ".#map"],
            Self::Archetypes => &[".ytyp", ".#typ"],
            Self::Audio => &[],
        }
    }
}

/// A value that names another file of the game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub kind: LinkKind,
    /// The name to look for: the value, or `0xXXXXXXXX` for a hash without a name.
    pub name: String,
}

/// Field names that name a file, per kind. `context` is the type of the
/// structure (`CBaseArchetypeDef`) or the name of the list the value is an
/// item of (`physicsDictionaries`); `None` means anywhere.
const LINKS: &[(Option<&str>, &str, LinkKind)] = &[
    // CEntityDef (and its MLO and time variants): the archetype the entity places.
    (None, "archetypeName", LinkKind::Model),
    // vehicles.meta, peds.meta and others: the model of the entry.
    (None, "modelName", LinkKind::Model),
    // CBaseArchetypeDef: the drawable or fragment that is drawn.
    (None, "assetName", LinkKind::Model),
    // An archetype's name is the name of its model.
    (Some("CBaseArchetypeDef"), "name", LinkKind::Model),
    (Some("CTimeArchetypeDef"), "name", LinkKind::Model),
    (Some("CMloArchetypeDef"), "name", LinkKind::Model),
    // CBaseArchetypeDef and vehicles.meta: the textures the model uses.
    (None, "textureDictionary", LinkKind::TextureDictionary),
    (None, "txdName", LinkKind::TextureDictionary),
    // CBaseArchetypeDef: the animations of the archetype.
    (None, "clipDictionary", LinkKind::ClipDictionary),
    // peds.meta: the ped's own animations.
    (None, "ClipDictionaryName", LinkKind::ClipDictionary),
    // vehicles.meta: the animations of a convertible roof.
    (None, "animConvRoofDictName", LinkKind::ClipDictionary),
    // CBaseArchetypeDef: a drawable dictionary the model is in.
    (None, "drawableDictionary", LinkKind::DrawableDictionary),
    // CBaseArchetypeDef: the archetype's collisions.
    (None, "physicsDictionary", LinkKind::PhysicsDictionary),
    // CMapData: the collisions the map loads with it.
    (Some("physicsDictionaries"), "Item", LinkKind::PhysicsDictionary),
    // CMapData: the map this one is a detail of (its LOD parent).
    (Some("CMapData"), "parent", LinkKind::Map),
    // vehicles.meta and peds.meta: the sounds of the entry.
    (None, "audioNameHash", LinkKind::Audio),
    (None, "audioName", LinkKind::Audio),
    (None, "AudioName", LinkKind::Audio),
];

/// Where a field is: the structure's element name and type.
#[derive(Debug, Clone, Copy, Default)]
pub struct Context<'a> {
    /// The element name of the structure (`Item`, `CMapData`, `physicsDictionaries`).
    pub tag: &'a str,
    /// Its `type` attribute (`CEntityDef`), if any.
    pub ty: Option<&'a str>,
}

/// The kind of file a field names, from its name and where it is.
pub fn link_kind(ctx: Context, key: &str) -> Option<LinkKind> {
    LINKS
        .iter()
        .find(|(context, k, _)| *k == key && context.is_none_or(|c| c == ctx.tag || ctx.ty == Some(c)))
        .map(|(_, _, kind)| *kind)
}

/// How a field name is matched against the unit table.
enum Pattern {
    Exact(&'static str),
    /// The name ends with this, after a lowercase letter (`fadeTimeMs`, not `Ms`).
    Suffix(&'static str),
}

/// What a number means, where the field's name says it for certain:
/// (pattern, number of components the value must have (0: any), note).
const UNITS: &[(Pattern, usize, &str)] = &[
    // CEntityDef, CBaseArchetypeDef: the distance at which the next level of
    // detail takes over. World coordinates of RAGE games are metres.
    (Pattern::Exact("lodDist"), 1, "metres"),
    (Pattern::Exact("childLodDist"), 1, "metres"),
    // CBaseArchetypeDef: the distance up to which high-detail textures are used.
    (Pattern::Exact("hdTextureDist"), 1, "metres"),
    // CBaseArchetypeDef: radius of the bounding sphere.
    (Pattern::Exact("bsRadius"), 1, "metres"),
    // Places and boxes in the world: x, y, z in world coordinates.
    (Pattern::Exact("position"), 3, "x, y, z in metres"),
    (Pattern::Exact("bbMin"), 3, "x, y, z in metres"),
    (Pattern::Exact("bbMax"), 3, "x, y, z in metres"),
    (Pattern::Exact("bsCentre"), 3, "x, y, z in metres"),
    (Pattern::Exact("entitiesExtentsMin"), 3, "x, y, z in metres"),
    (Pattern::Exact("entitiesExtentsMax"), 3, "x, y, z in metres"),
    (Pattern::Exact("streamingExtentsMin"), 3, "x, y, z in metres"),
    (Pattern::Exact("streamingExtentsMax"), 3, "x, y, z in metres"),
    // CEntityDef: the orientation as a quaternion (four components).
    (Pattern::Exact("rotation"), 4, "quaternion x, y, z, w"),
    // CEntityDef: scale factors (1 is the model's own size).
    (Pattern::Exact("scaleXY"), 1, "scale factor"),
    (Pattern::Exact("scaleZ"), 1, "scale factor"),
    // Names that end in a time unit.
    (Pattern::Suffix("Ms"), 1, "milliseconds"),
    (Pattern::Suffix("InSeconds"), 1, "seconds"),
    (Pattern::Suffix("Seconds"), 1, "seconds"),
];

/// The unit or meaning of a value, if its field name makes it certain.
pub fn unit(key: &str, value: &str) -> Option<&'static str> {
    let components = value.split(", ").filter(|c| c.trim().parse::<f64>().is_ok()).count();
    if components == 0 || components != value.split(", ").count() {
        return None;
    }
    UNITS.iter().find(|(p, n, _)| (*n == 0 || *n == components) && matches_pattern(p, key)).map(|(_, _, note)| *note)
}

fn matches_pattern(p: &Pattern, key: &str) -> bool {
    match p {
        Pattern::Exact(name) => key == *name,
        Pattern::Suffix(end) => {
            key.strip_suffix(end).is_some_and(|head| head.chars().last().is_some_and(|c| c.is_ascii_lowercase()))
        }
    }
}

/// The leading whole number of a value (`1572864  (0x180000)` → 1572864).
pub fn leading_integer(value: &str) -> Option<i64> {
    value.split_whitespace().next()?.parse().ok()
}

/// Flags: a number as its set bits, a list of names as one name per line.
/// Returns the value to show (if it changes) and a note.
pub fn flags(key: &str, value: &str) -> Option<(Option<String>, String)> {
    if !key.to_ascii_lowercase().contains("flag") {
        return None;
    }
    if let Some(n) = leading_integer(value) {
        return Some((None, bits_note(n as u32)));
    }
    let names: Vec<&str> = value.split([',', ' ', '\n', '\t']).filter(|t| !t.is_empty()).collect();
    let all_names = names.iter().all(|t| t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
    if names.is_empty() || !all_names || value == "—" {
        return None;
    }
    let note = if names.len() == 1 { "1 flag set".to_owned() } else { format!("{} flags set", names.len()) };
    Some((Some(names.join("\n")), note))
}

/// `bits 0x10 + 0x80000`: the set bits of a number without names for them.
fn bits_note(n: u32) -> String {
    let set: Vec<String> = (0..32).filter(|b| n & (1 << b) != 0).map(|b| format!("0x{:X}", 1u32 << b)).collect();
    match set.len() {
        0 => "no flags set".to_owned(),
        1 => format!("bit {} (no names for it in this file)", set[0]),
        _ => format!("bits {} (no names for them in this file)", set.join(" + ")),
    }
}

/// A field as the window shows it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Field {
    pub key: String,
    pub value: String,
    /// What the value means, the hash behind a name, …; empty if nothing.
    pub note: String,
    pub link: Option<Link>,
}

/// Explains one field: `raw_key` is its name in the XML, `key` and `value`
/// what [`super::parse`] made of them.
pub fn explain(ctx: Context, raw_key: &str, key: &str, value: &str, names: &dyn Names) -> Field {
    let mut notes = Vec::new();
    // A field named by a hash: its name counts for the unit and link tables too.
    let field_name = hash_of(raw_key).and_then(|h| names.name(h));
    let key = match &field_name {
        Some(name) => {
            notes.push(format!("field {raw_key}"));
            super::humanize(name)
        }
        None => key.to_owned(),
    };
    let raw_key = field_name.as_deref().unwrap_or(raw_key);
    let (value, hash) = resolve_value(value, names);
    if let Some(h) = &hash {
        notes.push(format!("name of {h}"));
    }
    let mut shown = value.clone();
    if let Some((list, note)) = flags(raw_key, &value) {
        shown = list.unwrap_or(shown);
        notes.push(note);
    }
    notes.extend(unit(raw_key, &value).map(str::to_owned));
    let link = link_kind(ctx, raw_key).and_then(|kind| link_to(kind, &value));
    notes.extend(link.as_ref().map(|l| l.kind.label().to_owned()));
    Field { key, value: shown, note: notes.join(" · "), link }
}

/// A value that is a hash: its name and the hash text, if it has a name.
fn resolve_value(value: &str, names: &dyn Names) -> (String, Option<String>) {
    match hash_of(value).and_then(|h| names.name(h)) {
        Some(name) => (name, Some(value.to_owned())),
        None => (value.to_owned(), None),
    }
}

/// The link of a value of a field that names a file (not for empty values).
fn link_to(kind: LinkKind, value: &str) -> Option<Link> {
    if value.is_empty() || value == "—" || value.contains(char::is_whitespace) {
        return None;
    }
    // An unknown hash is searched for as a hash.
    let name = match hash_of(value) {
        Some(h) => format!("0x{h:08X}"),
        None => value.to_owned(),
    };
    Some(Link { kind, name })
}

/// A filter text: matches what contains it, ignoring case, and the
/// `hash_XXXXXXXX` of it, so typing a name also finds where only its hash is.
#[derive(Debug, Clone, Default)]
pub struct Matcher {
    needle: String,
    hash: Option<String>,
}

impl Matcher {
    pub fn new(text: &str) -> Self {
        let needle = text.trim().to_lowercase();
        let hash = (!needle.is_empty() && !needle.contains(char::is_whitespace))
            .then(|| format!("hash_{:08x}", rage_core::hash::joaat(&needle)));
        Matcher { needle, hash }
    }

    pub fn is_empty(&self) -> bool {
        self.needle.is_empty()
    }

    /// Whether lowercase text matches.
    pub fn matches_lower(&self, lower: &str) -> bool {
        lower.contains(&self.needle) || self.hash.as_ref().is_some_and(|h| lower.contains(h.as_str()))
    }

    pub fn matches(&self, text: &str) -> bool {
        self.matches_lower(&text.to_lowercase())
    }
}

impl From<&str> for Matcher {
    fn from(text: &str) -> Self {
        Matcher::new(text)
    }
}
