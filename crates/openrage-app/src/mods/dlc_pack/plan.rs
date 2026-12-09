//! Sorting the files of the source folder into the pack ([`plan`]).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use super::{DataFile, Kind, Spec, check_name};

/// Stream files: they go into the pack's stream archive.
const STREAM_EXTENSIONS: [&str; 16] =
    ["ydr", "ydd", "yft", "ytd", "ybn", "ymap", "ytyp", "ycd", "ynv", "ynd", "ypt", "yed", "ywr", "yvr", "ymf", "ymt"];

/// Where each file of the source goes, before anything is written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    /// Source file → path inside `dlc.rpf` (a path inside the stream archive
    /// starts with that archive's path).
    pub files: Vec<(PathBuf, String)>,
    /// What `content.xml` lists, in order.
    pub data_files: Vec<DataFile>,
    /// Files that are not put into the pack, and other hints.
    pub warnings: Vec<String>,
}

impl Plan {
    /// The number of files that go into the pack.
    pub fn file_count(&self) -> usize {
        self.files.len()
    }
}

/// Vehicle metadata: file name, path in the pack, file type.
const VEHICLE_META: [(&str, &str, &str); 6] = [
    ("vehicles.meta", "common/data/levels/gta5/vehicles.meta", "VEHICLE_METADATA_FILE"),
    ("carcols.meta", "common/data/carcols.meta", "CARCOLS_FILE"),
    ("carvariations.meta", "common/data/carvariations.meta", "VEHICLE_VARIATION_FILE"),
    ("handling.meta", "common/data/handling.meta", "HANDLING_FILE"),
    ("vehiclelayouts.meta", "common/data/ai/vehiclelayouts.meta", "VEHICLE_LAYOUTS_FILE"),
    ("dlctext.meta", "common/data/dlctext.meta", "TEXTFILE_METAFILE"),
];

/// The archive inside the pack that holds the stream files.
fn stream_archive(spec: &Spec) -> String {
    match spec.kind {
        Kind::Vehicles => format!("x64/levels/gta5/vehicles/{}.rpf", spec.name),
        _ => format!("x64/levels/gta5/{0}/{0}.rpf", spec.name),
    }
}

/// Sorts the files of the source folder (see [`Kind`]).
pub fn plan(spec: &Spec) -> Result<Plan> {
    check_name(&spec.name)?;
    let Some(source) = &spec.source else {
        if spec.kind.needs_source() {
            bail!("a {} pack needs a folder with its files", spec.kind.id());
        }
        return Ok(Plan::default());
    };
    if spec.kind == Kind::Empty {
        bail!("an empty pack takes no folder");
    }
    let mut found = Vec::new();
    collect_files(source, source, &mut found)?;
    found.sort();
    let mut sorter = Sorter::new(spec);
    for (path, rel) in found {
        sorter.add(path, &rel)?;
    }
    let plan = sorter.finish();
    if plan.files.is_empty() {
        bail!("{} has no files that go into a {} pack", source.display(), spec.kind.id());
    }
    Ok(plan)
}

/// Builds a [`Plan`] one source file at a time.
struct Sorter<'a> {
    spec: &'a Spec,
    /// The stream archive's path in the pack.
    stream: String,
    plan: Plan,
    stream_used: bool,
    has_ytyp: bool,
    has_manifest: bool,
    /// Lowercase path in the pack → the source file put there.
    seen: HashMap<String, PathBuf>,
}

impl<'a> Sorter<'a> {
    fn new(spec: &'a Spec) -> Self {
        Sorter {
            spec,
            stream: stream_archive(spec),
            plan: Plan::default(),
            stream_used: false,
            has_ytyp: false,
            has_manifest: false,
            seen: Default::default(),
        }
    }

    /// Puts the file at `path` (`rel` in the source folder) into the plan, or
    /// warns that it is left out.
    fn add(&mut self, path: PathBuf, rel: &str) -> Result<()> {
        let Some(inner) = self.place(rel) else {
            self.plan.warnings.push(format!(
                "{rel} is left out: OpenRAGE does not know where it belongs in a {} pack",
                self.spec.kind.id()
            ));
            return Ok(());
        };
        if let Some(first) = self.seen.insert(inner.to_ascii_lowercase(), path.clone()) {
            bail!("{} and {} would both become {inner}", first.display(), path.display());
        }
        self.plan.files.push((path, inner));
        Ok(())
    }

    /// The path in the pack for the file `rel`; `None` if it has no place.
    fn place(&mut self, rel: &str) -> Option<String> {
        let name = rel.rsplit('/').next().unwrap_or(rel);
        let lower = name.to_ascii_lowercase();
        if let Some((_, inner, file_type)) = self.vehicle_meta(&lower) {
            self.plan.data_files.push(DataFile { path: (*inner).to_owned(), file_type });
            return Some((*inner).to_owned());
        }
        let ext = lower.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
        if !STREAM_EXTENSIONS.contains(&ext) {
            return None;
        }
        self.stream_used = true;
        self.has_ytyp |= ext == "ytyp";
        self.has_manifest |= lower == "_manifest.ymf";
        Some(format!("{}/{name}", self.stream))
    }

    /// The vehicle metadata entry for the file name `lower`, in a vehicles pack.
    fn vehicle_meta(&self, lower: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
        (self.spec.kind == Kind::Vehicles).then(|| VEHICLE_META.iter().find(|(n, ..)| *n == lower)).flatten()
    }

    /// The plan with the stream archive and the warnings about missing files.
    fn finish(mut self) -> Plan {
        if self.stream_used {
            self.plan.data_files.push(DataFile { path: self.stream, file_type: "RPF_FILE" });
        }
        if self.has_ytyp && !self.has_manifest {
            self.plan
                .warnings
                .push("there are .ytyp files but no _manifest.ymf; map objects may not load without one".to_owned());
        }
        if self.spec.kind == Kind::Vehicles {
            warn_missing_vehicle_meta(&mut self.plan);
        }
        self.plan
    }
}

/// Warns about vehicle metadata add-on vehicles cannot do without.
fn warn_missing_vehicle_meta(plan: &mut Plan) {
    for (name, ..) in VEHICLE_META.iter().take(2) {
        if !plan.data_files.iter().any(|d| d.path.ends_with(name)) {
            plan.warnings.push(format!("there is no {name}; add-on vehicles need one"));
        }
    }
}

/// All files below `dir` with their path relative to `root` (with `/`).
fn collect_files(root: &Path, dir: &Path, out: &mut Vec<(PathBuf, String)>) -> Result<()> {
    for item in fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let item = item?;
        let path = item.path();
        if item.file_type()?.is_dir() {
            collect_files(root, &path, out)?;
        } else if path.is_file() {
            let rel = path.strip_prefix(root).expect("below the root");
            let rel = rel.to_str().with_context(|| format!("{}: the name is not valid UTF-8", path.display()))?;
            out.push((path.clone(), rel.replace('\\', "/")));
        }
    }
    Ok(())
}
