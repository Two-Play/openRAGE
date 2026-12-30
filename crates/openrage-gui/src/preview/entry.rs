//! Pieces of the previews of files in archives (GTA V, RDR2, GTA IV and GTA VI): the facts each format stores
//! about an entry, and the parts of the file that are shown as text. Each format keeps its own rules; only the cut
//! of long text, the list of a script's strings and the facts-or-error shape are shared.

use super::{metadata_lines, table_text_preview, wpl_preview};
use crate::*;

/// The facts `info` gives about an opened archive, or the error that kept it from opening.
pub(super) fn info_or_error<T, E: ToString>(opened: Result<T, E>, info: impl FnOnce(&T) -> Meta) -> (Meta, String) {
    match opened {
        Ok(archive) => (info(&archive), String::new()),
        Err(e) => (vec![kv("Error", e)], String::new()),
    }
}

/// A GTA V resource: its version and page sizes, and a hex dump of its pages.
pub(super) fn rpf7_resource(rpf: &Rpf7, id: EntryId, entry: &rage_rpf::Entry, size: u32) -> (Meta, String) {
    let (sys, gfx) = entry.resource_page_sizes().unwrap_or_default();
    let mut meta = vec![
        kv("Resource version", entry.resource_version().unwrap_or_default()),
        kv("Stored", human_size(size as u64)),
        kv("System pages", human_size(sys)),
        kv("Graphics pages", human_size(gfx)),
    ];
    match rpf.read_resource_pages(id) {
        Ok(pages) => (meta, preview::hex_dump(&pages)),
        Err(e) => {
            meta.push(kv("Error", e));
            (meta, String::new())
        }
    }
}

/// A plain GTA V file: how it is stored, and its content.
pub(super) fn rpf7_file(rpf: &Rpf7, id: EntryId, stored_size: u32, size: u32, encrypted: bool) -> (Meta, String) {
    let mut meta = Meta::new();
    if stored_size > 0 {
        meta.push(kv("Compressed", format!("{} → {}", human_size(stored_size as u64), human_size(size as u64))));
    }
    if encrypted {
        meta.push(kv("Encrypted", "yes"));
    }
    match rpf.read(id) {
        Ok(data) => (meta, preview::render(&data)),
        Err(e) => (vec![kv("Error", e)], String::new()),
    }
}

/// How much of a table or of metadata the preview shows.
const TEXT_LIMIT: usize = 256 * 1024;

/// Cuts `text` to the preview's limit on a character boundary; whether it was cut.
pub(super) fn cut_long_text(text: &mut String) -> bool {
    if text.len() <= TEXT_LIMIT {
        return false;
    }
    let cut = (0..=TEXT_LIMIT).rev().find(|&i| text.is_char_boundary(i)).unwrap_or(0);
    text.truncate(cut);
    text.push_str("\n…\n");
    true
}

/// Appends the first 400 strings a script uses, one per line, and how many there are when there are more.
pub(super) fn push_strings(text: &mut String, strings: &[String]) {
    for st in strings.iter().take(400) {
        text.push_str(st);
        text.push('\n');
    }
    if strings.len() > 400 {
        text.push_str(&format!("… ({} in all)\n", strings.len()));
    }
}

/// Converted metadata after the entry's facts, or the error after them.
fn metadata_or_error(mut meta: Meta, xml: anyhow::Result<openrage_app::metadata::Xml>) -> (Meta, String) {
    match xml {
        Ok(xml) => {
            let (more, text) = metadata_lines(xml);
            meta.extend(more);
            (meta, text)
        }
        Err(err) => {
            meta.push(kv("Error", format!("{err:#}")));
            (meta, String::new())
        }
    }
}

/// How an RDR2 entry is compressed.
fn rpf8_compression(compression: rage_rpf::rpf8::Compression) -> String {
    use rage_rpf::rpf8::Compression;
    match compression {
        Compression::None => "none".to_owned(),
        Compression::Deflate => "deflate".to_owned(),
        Compression::Oodle => "Oodle".to_owned(),
        Compression::Unknown(n) => format!("unknown ({n})"),
    }
}

/// What an RDR2 archive stores about an entry besides its type and size.
pub(super) fn rpf8_facts(e: &rage_rpf::rpf8::Entry) -> Meta {
    let mut meta = Meta::new();
    meta.push(kv("Stored", openrage_app::extract::human_size(e.size_on_disk)));
    meta.push(kv("Compression", rpf8_compression(e.compression)));
    meta.push(kv("Encrypted", if e.is_encrypted() { format!("yes (key {})", e.key_id) } else { "no".to_owned() }));
    if let Some(v) = e.resource_version() {
        meta.push(kv("Resource version", v));
    }
    meta.push(kv("Hash", format!("0x{:08X}", e.hash)));
    meta
}

/// Whether an RDR2 entry is a text table.
pub(super) fn rpf8_is_text_table(rpf: &rage_rpf::Rpf8, i: usize, e: &rage_rpf::rpf8::Entry) -> bool {
    e.is_resource && openrage_app::texttable::is_rdr2_text_table(&rpf.entry_name(i))
}

/// Whether an RDR2 entry has an XML form and is small enough to convert for the preview.
pub(super) fn rpf8_is_metadata(rpf: &rage_rpf::Rpf8, i: usize, e: &rage_rpf::rpf8::Entry) -> bool {
    let name = rpf.entry_name(i);
    let form = openrage_app::gta4::TextForm::of(&name).is_some_and(|f| f.is_rdr2());
    let xml =
        form || openrage_app::metadata::in_game(Game::Rdr2, &name) || openrage_app::formats::extension(&name) == "yad";
    e.ext_id != 0 && xml && e.size() <= 64 << 20
}

/// Whether only the facts of an RDR2 entry are shown: a nested archive, or a very large file.
pub(super) fn rpf8_not_shown(e: &rage_rpf::rpf8::Entry) -> bool {
    e.ext_id == 0 || e.size() > 64 << 20
}

/// The pages of an RDR2 resource without a view of its own, as a hex dump.
pub(super) fn rpf8_pages(mut meta: Meta, res: Result<rage_resource::Resource, rage_rpf::RpfError>) -> (Meta, String) {
    match res {
        Ok(res) => (meta, preview::hex_dump(&res.system)),
        Err(err) => {
            meta.push(kv("Error", err));
            (meta, String::new())
        }
    }
}

/// The entry's metadata converted to XML after its facts.
pub(super) fn rpf8_metadata(rpf: &rage_rpf::Rpf8, i: usize, meta: Meta) -> (Meta, String) {
    metadata_or_error(meta, openrage_app::metadata::from_rpf8_entry(rpf, i))
}

/// The start of an RDR2 file as text when nearly all of it is printable, else as a hex dump.
pub(super) fn rpf8_text(mut meta: Meta, data: Result<Vec<u8>, rage_rpf::RpfError>) -> (Meta, String) {
    match data {
        Ok(data) => {
            let text = String::from_utf8_lossy(&data[..data.len().min(256 << 10)]).replace('\t', "    ");
            let printable = text.chars().filter(|c| !c.is_control() || c.is_whitespace()).count();
            if printable * 100 >= text.chars().count().max(1) * 95 {
                (meta, text)
            } else {
                (meta, preview::hex_dump(&data))
            }
        }
        Err(err) => {
            meta.push(kv("Error", err));
            (meta, String::new())
        }
    }
}

/// Memory sizes of a GTA IV resource and a hex dump of its system pages.
pub(super) fn gta4_resource(a: &rage_rpf::Gta4Archive, i: rage_rpf::Gta4EntryId, resource_type: u32) -> (Meta, String) {
    let mut meta = Meta::new();
    let (sys, gfx) = a.entry(i).resource_sizes().unwrap_or_default();
    meta.push(kv(
        "Resource",
        format!("RSC5 type {resource_type} ({})", openrage_app::gta4::resource_type_name(resource_type)),
    ));
    meta.push(kv("System memory", human_size(sys as u64)));
    meta.push(kv("Graphics memory", human_size(gfx as u64)));
    match a.read_resource(i) {
        Ok(res) => {
            let mut pages = res.system;
            pages.truncate(64 * 1024);
            (meta, preview::hex_dump(&pages))
        }
        Err(err) => {
            meta.push(kv("Error", err));
            (meta, String::new())
        }
    }
}

/// A GTA IV placement file as a table.
pub(super) fn gta4_wpl(a: &rage_rpf::Gta4Archive, i: rage_rpf::Gta4EntryId) -> (Meta, String) {
    let mut meta = Meta::new();
    let game = openrage_app::gta4::game_folder(a.path());
    let converted =
        a.read(i).map_err(anyhow::Error::from).and_then(|d| openrage_app::gta4::wpl_to_text(game.as_deref(), &d));
    let (more, text) = wpl_preview(table_text_preview("GTA IV placement file", converted));
    meta.extend(more);
    (meta, text)
}

/// A file of GTA IV with a text form as that text.
pub(super) fn gta4_text_form(
    a: &rage_rpf::Gta4Archive,
    i: rage_rpf::Gta4EntryId,
    form: openrage_app::gta4::TextForm,
) -> (Meta, String) {
    let game = with_names(form).then(|| openrage_app::gta4::game_folder(a.path())).flatten();
    let converted = a.read(i).map_err(anyhow::Error::from).and_then(|d| form.to_text(game.as_deref(), &d));
    super::text_form_preview(form, converted)
}

/// Whether the text consists of names the file has only the hashes of.
pub(super) fn with_names(form: openrage_app::gta4::TextForm) -> bool {
    form == openrage_app::gta4::TextForm::Streaming
}

/// The facts of a Scaleform movie or a video.
pub(super) fn media_rows(name: &str, data: &[u8]) -> Option<Meta> {
    let rows = openrage_app::media::is_media(name).then(|| openrage_app::media::rows(data).ok())??;
    Some(rows.into_iter().filter(|(_, v)| !v.is_empty()).collect())
}

/// Red Dead Redemption 2's metadata in a file without an extension, told by how it starts.
pub(super) fn unnamed_metadata(name: &str, data: &[u8]) -> Option<openrage_app::metadata::Xml> {
    let unnamed = openrage_app::formats::extension(name).is_empty() && data.starts_with(b"PSIN");
    unnamed.then(|| openrage_app::metadata::from_bytes_rdr2(data).ok())?
}

/// A GTA IV script's facts and the strings it uses.
pub(super) fn gta4_sco(a: &rage_rpf::Gta4Archive, i: rage_rpf::Gta4EntryId) -> (Meta, String) {
    let mut meta = Meta::new();
    let data = a.read(i).ok();
    match data.as_deref().and_then(openrage_app::gta4::sco_rows) {
        Some(rows) => {
            meta.extend(rows.into_iter().map(|(k, v)| kv(&k, v)));
            meta.push(note("Double-click to read the disassembly."));
        }
        None => meta.push(kv("Error", "not a GTA IV script")),
    }
    // The strings the script uses, like for GTA V scripts.
    let strings = data.and_then(|d| openrage_app::gta4::read_sco(&d).ok()).map(|s| s.strings()).unwrap_or_default();
    let mut text = String::new();
    if !strings.is_empty() {
        text.push_str("Strings used by the script:\n\n");
        push_strings(&mut text, &strings);
    }
    (meta, text)
}

/// A plain GTA IV file: how it is compressed, and its content when it is not large.
pub(super) fn gta4_file(
    a: &rage_rpf::Gta4Archive,
    i: rage_rpf::Gta4EntryId,
    stored: u64,
    compressed: bool,
) -> (Meta, String) {
    let e = a.entry(i);
    let mut meta = Meta::new();
    if compressed {
        meta.push(kv("Compressed", format!("{} → {}", human_size(stored), human_size(e.size()))));
    }
    if e.size() > 4 << 20 {
        return (meta, String::new());
    }
    match a.read(i) {
        Ok(data) => (meta, preview::render(openrage_app::textfile::without_filling(&e.name, &data))),
        Err(err) => (vec![kv("Error", err)], String::new()),
    }
}

/// How a recovered GTA VI file is stored.
fn rpf9_stored_as(e: &rage_rpf::rpf9::Entry) -> String {
    match e.kind {
        rage_rpf::rpf9::Kind::Bink2 => "Bink 2 video".to_owned(),
        rage_rpf::rpf9::Kind::Awc => "audio container".to_owned(),
        rage_rpf::rpf9::Kind::Zlib if e.streams > 1 => format!("{} zlib streams", e.streams),
        rage_rpf::rpf9::Kind::Zlib => "zlib stream".to_owned(),
        rage_rpf::rpf9::Kind::Native { slot } => format!("slot {slot}"),
        rage_rpf::rpf9::Kind::Loose => "extracted file".to_owned(),
        rage_rpf::rpf9::Kind::Modded { .. } => "file of the mods folder".to_owned(),
    }
}

/// Where a recovered GTA VI file is, how it is stored, and its resource parts.
pub(super) fn rpf9_facts(rpf: &rage_rpf::Rpf9, e: &rage_rpf::rpf9::Entry) -> Meta {
    let mut meta = vec![
        match rpf.modded_file(e) {
            Some((path, _)) => kv("Mods folder", path.display()),
            None => kv("Offset", format!("0x{:x}", e.offset)),
        },
        kv("Stored", openrage_app::extract::human_size(e.stored)),
        kv("Stored as", rpf9_stored_as(e)),
    ];
    if let Some((system, graphics)) = rpf.resource_parts(e) {
        meta.push(kv("System part", openrage_app::extract::human_size(system)));
        meta.push(kv("Graphics part", openrage_app::extract::human_size(graphics)));
    }
    meta
}

/// A GTA VI file's metadata as XML, when it is metadata that is small enough and converts.
pub(super) fn rpf9_metadata(
    rpf: &rage_rpf::Rpf9,
    i: usize,
    e: &rage_rpf::rpf9::Entry,
) -> Option<openrage_app::metadata::Xml> {
    if openrage_app::metadata::in_game(Game::Gta6, &rpf.entry_name(e)) && e.size <= 64 << 20 {
        return openrage_app::metadata::from_rpf9(rpf, i).ok();
    }
    None
}

/// Whether a GTA VI file is never shown as text: video, audio or a nested archive.
pub(super) fn rpf9_never_text(rpf: &rage_rpf::Rpf9, e: &rage_rpf::rpf9::Entry) -> bool {
    matches!(e.kind, rage_rpf::rpf9::Kind::Bink2 | rage_rpf::rpf9::Kind::Awc) || rpf.is_archive(e)
}

/// The first MiB of a GTA VI file, unpacked; `None` after an error, which is then in `meta`.
pub(super) fn rpf9_start(rpf: &rage_rpf::Rpf9, e: &rage_rpf::rpf9::Entry, meta: &mut Meta) -> Option<Vec<u8>> {
    // The start is enough for a look; large files are not unpacked whole.
    let mut start = Vec::new();
    let mut limited = LimitedWriter { out: &mut start, left: 1 << 20 };
    match rpf.copy_to(e, &mut limited) {
        Ok(_) => {}
        Err(_) if limited.left == 0 => meta.push(note("Showing the start; Extract… saves all of it.")),
        Err(err) => {
            meta.push(kv("Error", err));
            return None;
        }
    }
    Some(start)
}

/// The start of the text of a GTA VI file that can be changed as text; `None` for other files.
pub(super) fn rpf9_form(rpf: &rage_rpf::Rpf9, i: usize, name: &str) -> Option<String> {
    use openrage_app::gta6::forms::Form;
    // (What has an XML is shown as a model.)
    let form = Form::of(name).filter(|f| f.can_import() && f.extension() == "txt")?;
    let text = openrage_app::rpf9::file(rpf, i).and_then(|data| form.to_text(name, &data));
    let mut text = text.unwrap_or_else(|e| format!("{e:#}"));
    cut_long_text(&mut text);
    Some(text)
}

/// The start of a GTA VI file as its strings, or as text or hex when it has none.
pub(super) fn rpf9_text(start: &[u8]) -> String {
    // A start that was cut off ends in the middle of a string.
    let whole = start.iter().rposition(|b| *b == 0).map_or(start, |end| &start[..=end]);
    let text = crate::docs::zero_ended_strings(whole);
    preview::render(text.as_deref().unwrap_or(start))
}

/// Takes up to `left` bytes, then fails, which ends the unpacking.
struct LimitedWriter<'a> {
    out: &'a mut Vec<u8>,
    left: usize,
}

impl std::io::Write for LimitedWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.left == 0 {
            return Err(std::io::ErrorKind::WriteZero.into());
        }
        let n = buf.len().min(self.left);
        self.out.extend_from_slice(&buf[..n]);
        self.left -= n;
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
