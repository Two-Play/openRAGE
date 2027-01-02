//! Text, script and XML files: opening, editing and exporting them.

use crate::*;
use openrage_app::gta4::TextForm;
use openrage_app::textfile::TextFile;

/// Reads a file as the game sees it (mods included).
pub(crate) fn read_file(ui: &AppWindow, vpath: &str) -> anyhow::Result<Vec<u8>> {
    let _ = ui;
    let (game_dir, keys) = with_app(|a| (a.game_dir.clone(), a.keys.clone()));
    let game_dir = game_dir.ok_or_else(|| anyhow::anyhow!("no game folder"))?;
    read_vpath(&game_dir, vpath, keys)
}

/// Reads a file off the UI thread.
pub(crate) fn read_vpath(game_dir: &Path, vpath: &str, keys: Option<Arc<GtaVKeys>>) -> anyhow::Result<Vec<u8>> {
    match rage_mods::resolve(game_dir, vpath, keys)?.0 {
        Node::ArchiveFile(rpf, id) => Ok(rpf.read(id)?),
        Node::PlainFile(p) => Ok(std::fs::read(p)?),
        Node::Rpf8File(rpf, i) => {
            let entry =
                rpf.entries().and_then(|e| e.get(i)).ok_or_else(|| anyhow::anyhow!("archive table not readable"))?;
            // A particle file is edited as a whole resource file (header and pages), not as its pages only.
            if vpath.to_ascii_lowercase().ends_with(".ypt") && entry.resource_version().is_some() {
                return Ok(rpf.resource_file(entry)?);
            }
            Ok(rpf.read(entry)?)
        }
        Node::Gta4File(a, id) => Ok(a.read(id)?),
        Node::Rpf9File(rpf, i) => Ok(rpf.read_at(i)?),
        _ => anyhow::bail!("{vpath} is not a file"),
    }
}

/// Opens the list of what a GTA VI file holds (motions, rigs, particle rules, a script's sizes, …)
/// in a window of its own, with every list in full. `false` if the file is not of such a kind.
pub(crate) fn open_contents_list(ui: &AppWindow, vpath: &str) -> bool {
    let Some(text) = contents_text(vpath) else { return false };
    editor::open(ui, editor::Document::listing(vpath.to_owned(), text));
    true
}

/// The list of what a GTA VI file holds, as text; `None` if the file is not of such a kind.
pub(crate) fn contents_text(vpath: &str) -> Option<String> {
    let (game_dir, keys) = with_app(|a| (a.game_dir.clone(), a.keys.clone()));
    let Ok((Node::Rpf9File(rpf, i), _)) = rage_mods::resolve(&game_dir?, vpath, keys) else { return None };
    openrage_app::gta6::facts::report(&rpf, i, &vpath.to_ascii_lowercase())
}

/// Reads a file of Red Dead Redemption 2 as it is outside an archive, resources with their header.
pub(crate) fn read_rdr2_file(vpath: &str) -> anyhow::Result<Vec<u8>> {
    let game_dir = with_app(|a| a.game_dir.clone());
    let game_dir = game_dir.ok_or_else(|| anyhow::anyhow!("no game folder"))?;
    openrage_app::rdr2::metadata::file(&game_dir, vpath)
}

/// A file of GTA VI as Extract saves it, a resource with what says how to read it.
pub(crate) fn read_gta6_file(vpath: &str) -> anyhow::Result<Vec<u8>> {
    let game_dir = with_app(|a| a.game_dir.clone()).ok_or_else(|| anyhow::anyhow!("no game folder"))?;
    openrage_app::gta6::install::read_file(&game_dir, vpath)
}

/// Whether the open game's binary metadata can be written from XML, and whether it is Red Dead Redemption 2.
pub(crate) fn metadata_game() -> Option<bool> {
    match current_game(&["rdr2", "gta5"])? {
        Game::Rdr2 => Some(true),
        Game::Gta5(_) => Some(false),
        Game::Gta4 | Game::Gta6 => None,
    }
}

/// Reads a metadata file as it is outside an archive, to put edited XML back into.
pub(crate) fn read_metadata(vpath: &str) -> anyhow::Result<openrage_app::metadata::Original> {
    let rdr2 = metadata_game().ok_or_else(|| anyhow::anyhow!("metadata of this game cannot be written"))?;
    let data = if rdr2 {
        read_rdr2_file(vpath)?
    } else {
        let (game_dir, keys) = with_app(|a| (a.game_dir.clone(), a.keys.clone()));
        read_vpath(&game_dir.ok_or_else(|| anyhow::anyhow!("no game folder"))?, vpath, keys)?
    };
    Ok(openrage_app::metadata::Original { data, rdr2 })
}

/// Opens a text file: XML in the XML window (tree, fields, colored text),
/// anything else in the text editor.
pub(crate) fn open_text_file(ui: &AppWindow, vpath: String) {
    let lower = vpath.to_ascii_lowercase();
    // Binary files that the editor shows in their text form (GTA IV's web pages, path nodes, …).
    let form = matches!(text_file(&vpath), Some(TextFile::Form(form)) if form.in_window());
    if form || lower.ends_with(".ysc") || openrage_app::texttable::is_rdr2_text_table(&vpath) {
        return open_editor(ui, vpath);
    }
    ui.set_status(told(format!("Opening {vpath} …")).into());
    let data = match read_file(ui, &vpath) {
        Ok(d) => d,
        Err(e) => return show_error(ui, format!("Cannot open {vpath}: {e:#}")),
    };
    if let Ok(xml) = openrage_app::metadata::from_bytes(&data)
        && xml.encoding == openrage_app::metadata::Encoding::Text
        && openrage_app::xmltree::parse(&xml.text).is_ok()
    {
        xmlview::open(ui, vpath, xml);
        ui.set_status(SharedString::new());
        return;
    }
    open_text_data(ui, vpath, &data);
}

/// A table of strings that each end with a zero byte (GTA VI keeps texts
/// that way), one string per line; `None` for anything else.
pub(crate) fn zero_ended_strings(data: &[u8]) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(data).ok()?;
    let plain = |c: char| !c.is_control() || matches!(c, '\0' | '\t' | '\r' | '\n');
    (text.contains('\0') && text.chars().all(plain)).then(|| {
        let lines: Vec<String> = text.trim_end_matches('\0').split('\0').map(|s| s.replace('\n', "\\n")).collect();
        lines.join("\n").into_bytes()
    })
}

pub(crate) fn open_text_data(ui: &AppWindow, vpath: String, data: &[u8]) {
    let opened = editor::Document::from_file(vpath.clone(), data).or_else(|e| {
        let mut doc =
            zero_ended_strings(data).and_then(|lines| editor::Document::from_bytes(vpath.clone(), &lines)).ok_or(e)?;
        doc.locked_reason = "A table of strings, shown one per line for reading.".into();
        Ok::<_, String>(doc)
    });
    match opened {
        Ok(doc) => {
            editor::open(ui, doc);
            ui.set_status(SharedString::new());
        }
        Err(e) => show_error(ui, format!("Cannot open {vpath} as text ({e}); use Extract… instead.")),
    }
}

/// How a binary file that the editor shows as text is converted: placements, path nodes, records and the like, and
/// the files of GTA VI whose text can be put back.
pub(crate) fn editor_form(vpath: &str) -> Option<TextFile> {
    text_file(vpath).filter(|kind| match kind {
        TextFile::Form(form) => form.in_window(),
        TextFile::Gta6(_) => kind.can_import(),
        TextFile::Table(_) | TextFile::Particles => false,
    })
}

/// Why a text made from a file is not opened in the editor ([`editor::LONGEST_TEXT`]).
const TOO_LONG: &str =
    "its text is too long for the text editor: export it as text, change that file and use Import text…";

/// Such a file as a document, converted back on saving.
pub(crate) fn form_document(ui: &AppWindow, kind: TextFile, vpath: String) -> anyhow::Result<editor::Document> {
    let game = with_app(|a| a.game_dir.clone());
    let data = read_text_original(ui, kind, &vpath)?;
    let text = kind.to_text(game.as_deref(), &vpath, &data)?;
    anyhow::ensure!(text.len() <= editor::LONGEST_TEXT, TOO_LONG);
    Ok(editor::Document::text_form(vpath, kind, text, data))
}

/// Opens the effects of a particle file, their parts and values in a window of their own.
pub(crate) fn open_effects(ui: &AppWindow, vpath: String) {
    ui.set_status(told(format!("Opening {vpath} …")).into());
    // GTA VI's files only say with what their archive knows how they are read.
    let read =
        if vpath.to_ascii_lowercase().ends_with(".#pt") { read_gta6_file(&vpath) } else { read_file(ui, &vpath) };
    let opened = read.map_err(|e| format!("{e:#}")).and_then(|d| particles_ui::open(ui, vpath.clone(), d));
    match opened {
        Ok(()) => ui.set_status(SharedString::new()),
        Err(e) => show_error(ui, format!("Cannot open {vpath}: {e}")),
    }
}

pub(crate) fn open_editor(ui: &AppWindow, vpath: String) {
    if vpath.to_ascii_lowercase().ends_with(".ysc") {
        return open_script_view(ui, vpath);
    }
    if openrage_app::texttable::is_rdr2_text_table(&vpath) {
        ui.set_status(told(format!("Reading {vpath} …")).into());
        match editor::Document::rdr2_text_table(&vpath) {
            Ok(doc) => {
                editor::open(ui, doc);
                ui.set_status(SharedString::new());
            }
            Err(e) => show_error(ui, format!("Cannot read {vpath}: {e:#}")),
        }
        return;
    }
    ui.set_status(told(format!("Opening {vpath} …")).into());
    if vpath.to_ascii_lowercase().ends_with(".ypt") {
        return open_effects(ui, vpath);
    }
    if let Some(kind) = editor_form(&vpath) {
        match form_document(ui, kind, vpath.clone()) {
            Ok(doc) => {
                editor::open(ui, doc);
                ui.set_status(SharedString::new());
            }
            Err(e) => show_error(ui, format!("Cannot open {vpath}: {e:#}")),
        }
        return;
    }
    match read_file(ui, &vpath) {
        Ok(data) => open_text_data(ui, vpath, &data),
        Err(e) => show_error(ui, format!("Cannot open {vpath}: {e:#}")),
    }
}

/// Disassembles a script (`.ysc`).
pub(crate) fn read_script_listing(ui: &AppWindow, vpath: &str) -> anyhow::Result<String> {
    let data = read_file(ui, vpath)?;
    if vpath.to_ascii_lowercase().ends_with(".sco") {
        let name = vpath.rsplit('/').next().unwrap_or(vpath);
        return openrage_app::gta4::sco_listing(name, &data);
    }
    let res = rage_resource_from(&data)?;
    let s = rage_formats::ysc::parse(&res)?;
    let header = script_header(&s);
    Ok(header + &s.listing(openrage_app::natives::name).map_err(|e| anyhow::anyhow!(e))?)
}

pub(crate) fn rage_resource_from(data: &[u8]) -> anyhow::Result<rage_resource::Resource> {
    Ok(rage_resource::Resource::from_rsc7(data)?)
}

pub(crate) fn script_header(s: &rage_formats::ysc::Script) -> String {
    format!(
        "// {}: {} of code, {} natives, {} statics, {} strings\n// {}\n",
        s.name,
        human_size(s.code.len() as u64),
        s.natives.len(),
        s.statics.len(),
        s.all_strings().len(),
        if openrage_app::natives::count() > 0 {
            "Native calls show the native's name and hash; strings are noted next to STRING."
        } else {
            "Native calls show the native's hash (Help → Load native names… adds names); strings are noted next to STRING."
        }
    )
}

/// Shows a script's disassembly in a read-only editor window.
pub(crate) fn open_script_view(ui: &AppWindow, vpath: String) {
    ui.set_status(told(format!("Disassembling {vpath} …")).into());
    match read_script_listing(ui, &vpath) {
        Ok(text) => {
            editor::open(ui, editor::Document::script(vpath, text));
            ui.set_status(SharedString::new());
        }
        Err(e) => show_error(ui, format!("Cannot disassemble {vpath}: {e:#}")),
    }
}

/// Reads a metadata file and converts it to XML.
pub(crate) fn read_xml(ui: &AppWindow, vpath: &str) -> anyhow::Result<openrage_app::metadata::Xml> {
    // RDR2 and GTA VI keep much of their metadata as resources, which the game's own
    // resolution reads; GTA V files are read like any other file.
    if let Some((dir, keys)) = with_app(|a| a.game_dir.clone().map(|d| (d, a.keys.clone())))
        && matches!(detect::game_of(&dir, &["rdr2", "gta4", "gta5", "gta6"]), Some(Game::Rdr2 | Game::Gta6))
    {
        return openrage_app::metadata::load(&dir, keys, vpath);
    }
    let data = read_file(ui, vpath)?;
    if let Some((dir, keys)) = with_app(|a| a.game_dir.clone().map(|d| (d, a.keys.clone()))) {
        openrage_app::audiodata::register_names(&dir, keys, vpath);
    }
    if let Some(form) = TextForm::of(vpath).filter(|f| f.is_gta5()) {
        return form.to_xml(&data);
    }
    openrage_app::metadata::from_bytes(&data)
}

/// Shows a metadata file as XML in a read-only editor window.
pub(crate) fn open_xml_view(ui: &AppWindow, vpath: String) {
    ui.set_status(told(format!("Converting {vpath} to XML …")).into());
    match read_xml(ui, &vpath) {
        Ok(xml) => {
            xmlview::open(ui, vpath, xml);
            ui.set_status(SharedString::new());
        }
        Err(e) => show_error(ui, format!("Cannot convert {vpath}: {e:#}")),
    }
}

/// Asks for a file name and writes a Scaleform movie as `.swf` for Flash tools.
pub(crate) fn export_swf(ui: &AppWindow, vpath: String) {
    // Also before the read: the file may be half rewritten.
    if mods_ui::refuse_while_writing(ui) {
        return;
    }
    let swf = match read_file(ui, &vpath).and_then(|d| Ok(rage_formats::media::gfx_to_swf(&d)?)) {
        Ok(s) => s,
        Err(e) => return show_error(ui, format!("Cannot convert {vpath}: {e:#}")),
    };
    let name = vpath.rsplit('/').next().unwrap_or(&vpath);
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s).to_owned();
    let title = export_title(Format::Swf);
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let Some(path) = rfd::FileDialog::new()
            .set_title(title)
            .set_file_name(format!("{stem}.swf"))
            .add_filter("Flash movie", &["swf"])
            .save_file()
        else {
            return;
        };
        let _ = weak.upgrade_in_event_loop(move |ui| {
            let hint = " (open it with a Flash tool such as JPEXS or Ruffle)";
            write_export(&ui, path, swf, hint, mods_ui::main_only());
        });
    });
}

/// Writes an exported file to `path` in the background, unless a writer runs; `hint` follows the path in the
/// status.
pub(crate) fn write_export(
    ui: &AppWindow,
    path: PathBuf,
    data: Vec<u8>,
    hint: &'static str,
    notice: mods_ui::Notice,
) -> Option<std::thread::JoinHandle<()>> {
    mods_ui::start_export(ui, notice, move || match std::fs::write(&path, data) {
        Ok(()) => format!("Exported {}{hint}", path.display()),
        Err(e) => format!("Export failed: {e}"),
    })
}

/// The text form of the file called `name` in the open game, if it has one.
pub(crate) fn text_file(name: &str) -> Option<TextFile> {
    match file_types::open_game() {
        Some(game) => TextFile::in_game(game, name),
        None => TextFile::of(name, false),
    }
}

/// Reads a file to turn it into text, or to put a text back into it.
pub(crate) fn read_text_original(ui: &AppWindow, kind: TextFile, vpath: &str) -> anyhow::Result<Vec<u8>> {
    match kind {
        TextFile::Gta6(_) => read_gta6_file(vpath),
        TextFile::Particles => read_rdr2_file(vpath),
        TextFile::Table(_) | TextFile::Form(_) if file_types::open_game() == Some(Game::Rdr2) => read_rdr2_file(vpath),
        _ => read_file(ui, vpath),
    }
}

/// Asks for a file name and writes a file with a text form as text (`.oxt` for `.gxt2`, like OpenIV).
pub(crate) fn export_text(ui: &AppWindow, vpath: String) {
    let Some(kind) = text_file(&vpath) else { return };
    // Also before the read: the file may be half rewritten.
    if mods_ui::refuse_while_writing(ui) {
        return;
    }
    let game = with_app(|a| a.game_dir.clone());
    let text = match read_text_original(ui, kind, &vpath).and_then(|d| kind.to_text(game.as_deref(), &vpath, &d)) {
        Ok(t) => t,
        Err(e) => return show_error(ui, format!("Cannot convert {vpath}: {e:#}")),
    };
    let name = kind.text_file_name(vpath.rsplit('/').next().unwrap_or(&vpath));
    let title = export_title(Format::Text);
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let Some(path) = rfd::FileDialog::new()
            .set_title(title)
            .set_file_name(name)
            .add_filter(kind.name(), &[kind.text_extension()])
            .save_file()
        else {
            return;
        };
        let _ = weak.upgrade_in_event_loop(move |ui| {
            write_export(&ui, path, text.into(), "", mods_ui::main_only());
        });
    });
}

/// Asks for a file name and writes a metadata file as XML (`name.ymap.xml`, like CodeWalker).
pub(crate) fn export_xml(ui: &AppWindow, vpath: String) {
    export_xml_from(ui, vpath, mods_ui::main_only());
}

/// [`export_xml`] asked for in a window that shows a refusal too.
pub(crate) fn export_xml_from(ui: &AppWindow, vpath: String, notice: mods_ui::Notice) {
    // Also before the read: the file may be half rewritten.
    if mods_ui::refuse_while_writing(ui) {
        return notice(true);
    }
    let xml = match read_xml(ui, &vpath) {
        Ok(x) => x,
        Err(e) => return show_error(ui, format!("Cannot convert {vpath}: {e:#}")),
    };
    let name = vpath.rsplit('/').next().unwrap_or(&vpath).to_owned();
    let title = export_title(Format::Xml);
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let Some(path) = rfd::FileDialog::new()
            .set_title(title)
            .set_file_name(format!("{name}.xml"))
            .add_filter("XML", &["xml"])
            .save_file()
        else {
            return;
        };
        let _ = weak.upgrade_in_event_loop(move |ui| {
            write_export(&ui, path, xml.text.into(), "", notice);
        });
    });
}

/// Saves a file into the mods folder (inside an archive or as a loose file),
/// recorded in the journal; calls `done` on the UI thread.
pub(crate) fn save_file(
    ui: &AppWindow,
    vpath: String,
    data: Vec<u8>,
    description: String,
    done: impl FnOnce(Result<String, String>) + Send + 'static,
) {
    // An editor window stays usable while the main window works: its save must wait for that writer.
    if mods_ui::refuse_while_writing(ui) {
        return done(Err(mods_ui::WAIT_FOR_TASK.to_owned()));
    }
    let Some((game_dir, keys)) = with_app(|a| Some((a.game_dir.clone()?, a.keys.clone()))) else { return };
    let current = with_app(|a| a.listing.as_ref().map(|l| l.vpath.clone())).unwrap_or_default();
    // Busy until it is written: no other writer may start beside the save.
    set_busy(ui, true, format!("Saving {}…", vpath.rsplit('/').next().unwrap_or_default()));
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let result = (|| -> anyhow::Result<(String, bool)> {
            match install::split(&game_dir, &vpath) {
                Some(t) => {
                    let applied =
                        install::apply(&game_dir, keys, &t.archive, &[(t.inner, Op::Set(data))], &description)?;
                    Ok((format!("Saved into {}", applied.path.display()), applied.created))
                }
                None => {
                    let path = install::put_loose(&game_dir, &vpath, &data, &description)?;
                    Ok((format!("Saved {}", path.display()), false))
                }
            }
        })();
        let ide = vpath.to_ascii_lowercase().ends_with(".ide");
        if ide && result.is_ok() {
            // New or renamed models: read the definitions again.
            openrage_app::gta4::forget_texture_index(&game_dir);
        }
        let _ = weak.upgrade_in_event_loop(move |ui| {
            set_busy(&ui, false, String::new());
            if result.is_ok() {
                after_mods_change(&ui, &current);
            }
            done(result.map(saved_message).map_err(|e| format!("{e:#}")));
        });
    });
}

/// What is said after a save; `copied` if the archive was copied into the mods folder for it.
fn saved_message((message, copied): (String, bool)) -> String {
    let note =
        if copied { text_with(" (archive copied into the {} folder first)", overlay_name()) } else { String::new() };
    noted(told(&message) + &note)
}

/// Opens a read-only copy of a file with the system's default application.
pub(crate) fn open_with_system(ui: &AppWindow, vpath: String) {
    let data = match read_file(ui, &vpath) {
        Ok(d) => d,
        Err(e) => {
            show_error(ui, format!("Cannot open {vpath}: {e:#}"));
            return;
        }
    };
    let name = vpath.rsplit('/').next().unwrap_or("file").to_owned();
    // Archive contents are untrusted: the system would run programs and
    // scripts instead of showing them.
    if openrage_app::plugins::is_executable(&name) {
        ui.set_status(told(format!("{name} could run as a program; export it instead to look at it")).into());
        return;
    }
    let result = (|| -> std::io::Result<PathBuf> {
        let dir = std::env::temp_dir().join("openrage-open").join(format!("{:x}", rage_core::hash::joaat(&vpath)));
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(vfs::safe_relative_path(&name).unwrap_or_else(|| "file".into()));
        if path.exists() {
            let mut perms = std::fs::metadata(&path)?.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(false);
            std::fs::set_permissions(&path, perms)?;
        }
        std::fs::write(&path, &data)?;
        let mut perms = std::fs::metadata(&path)?.permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&path, perms)?;
        Ok(path)
    })();
    let path = match result {
        Ok(p) => p,
        Err(e) => {
            show_error(ui, format!("Cannot write a copy: {e}"));
            return;
        }
    };
    let launched = if cfg!(target_os = "windows") {
        // Not `cmd /C start`: cmd.exe would interpret `&`, `|` and `^` in the
        // file name (which comes from the archive) as commands.
        std::process::Command::new("explorer.exe").arg(&path).spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(&path).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(&path).spawn()
    };
    let msg = match launched {
        Ok(_) => format!("Opened a read-only copy: {}", path.display()),
        Err(e) => format!("Cannot start the system app: {e}"),
    };
    ui.set_status(told(msg).into());
}

#[cfg(test)]
mod tests;
