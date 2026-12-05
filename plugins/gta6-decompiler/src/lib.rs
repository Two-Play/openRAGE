//! OpenRAGE plugin: GTA VI scripts (`.#script`) as C-like code.
//!
//! * Preview: the script decompiled. Calls into other scripts are resolved by
//!   reading those scripts from the same folder (needs `read-game`).
//! * Export (also on folders and archives): one `.c` file per script, plus
//!   `_summary.txt`; calls between the exported scripts are resolved.

pub mod decompile;
pub mod natives;
mod opcodes;
pub mod script;

use std::collections::HashMap;

use decompile::Resolver;
use script::{Script, functions, instructions};

/// Signatures `(code offset → (argument slots, result slots))` of a script's functions.
pub fn signatures(s: &Script) -> HashMap<u32, (u32, u32)> {
    let (ins, _) = instructions(&s.code);
    functions(&ins).iter().map(|f| (f.offset, (f.args, f.returns))).collect()
}

/// Resolves calls with scripts already in memory (by name hash).
pub struct Known(pub HashMap<u32, HashMap<u32, (u32, u32)>>);

impl Resolver for Known {
    fn signature(&mut self, hash: u32, offset: u32) -> Option<(u32, u32)> {
        self.0.get(&hash)?.get(&offset).copied()
    }
}

/// The script name of a file: `a/b/foo.#script` → `foo`.
pub fn script_name(vpath: &str) -> &str {
    let file = vpath.rsplit(['/', '\\']).next().unwrap_or(vpath);
    file.strip_suffix(".#script").unwrap_or(file)
}

#[cfg(target_family = "wasm")]
mod plugin {
    use super::*;
    use crate::decompile::decompile;
    use crate::natives::Natives;
    use crate::script::joaat;
    use openrage_plugin_sdk::prelude::*;

    /// Reads the scripts a preview calls into from the folder of the file,
    /// when the plugin may read the game.
    struct Folder {
        dir: String,
        by_hash: Option<HashMap<u32, String>>,
        known: Known,
    }

    impl Folder {
        fn new(vpath: &str) -> Folder {
            let dir = vpath.rsplit_once(['/', '\\']).map_or("", |(d, _)| d).to_owned();
            Folder { dir, by_hash: None, known: Known(HashMap::new()) }
        }
    }

    impl Resolver for Folder {
        fn signature(&mut self, hash: u32, offset: u32) -> Option<(u32, u32)> {
            if let Some(sig) = self.known.signature(hash, offset) {
                return Some(sig);
            }
            if self.by_hash.is_none() {
                let entries = list_dir(&self.dir).unwrap_or_default();
                self.by_hash = Some(
                    entries
                        .iter()
                        .filter(|e| !e.is_dir && e.name.ends_with(".#script"))
                        .map(|e| (joaat(script_name(&e.name)), e.name.clone()))
                        .collect(),
                );
            }
            let name = self.by_hash.as_ref()?.get(&hash)?.clone();
            let path = if self.dir.is_empty() { name } else { format!("{}/{name}", self.dir) };
            let script = Script::parse(&read_file(&path).ok()?).ok()?;
            self.known.0.insert(hash, signatures(&script));
            self.known.signature(hash, offset)
        }
    }

    struct Decompiler;

    impl Plugin for Decompiler {
        fn preview(vpath: String, data: Vec<u8>) -> Result<Preview, String> {
            let script = Script::parse(&data)?;
            let natives = Natives::builtin();
            let out = decompile(&script, openrage_plugin_sdk::file_name(&vpath), &natives, &mut Folder::new(&vpath));
            let st = &out.stats;
            Ok(Preview::text(out.code)
                .with("Functions", st.functions)
                .with("Instructions", st.instructions)
                .with("Natives called", st.natives.len())
                .with("Not understood", st.opaque)
                .with("Calls not resolved", st.unresolved_calls))
        }

        fn run_action(action: String, inputs: Vec<Input>) -> Result<Vec<OutputFile>, String> {
            if action != "export" {
                return Err(format!("unknown action {action:?}"));
            }
            let natives = Natives::builtin();
            let mut scripts = Vec::new();
            let mut summary =
                String::from("script\tfunctions\tinstructions\tnatives\tnot understood\tcalls not resolved\n");
            for input in &inputs {
                match Script::parse(&input.data) {
                    Ok(s) => scripts.push((input.vpath.clone(), s)),
                    Err(e) => summary.push_str(&format!("# {}: {e}\n", input.vpath)),
                }
            }
            let mut known = Known(scripts.iter().map(|(_, s)| (s.name_hash, signatures(s))).collect());
            let mut files = Vec::new();
            for (vpath, s) in &scripts {
                let name = script_name(vpath);
                let out = decompile(s, openrage_plugin_sdk::file_name(vpath), &natives, &mut known);
                let st = &out.stats;
                summary.push_str(&format!(
                    "{name}\t{}\t{}\t{}\t{}\t{}\n",
                    st.functions,
                    st.instructions,
                    st.natives.len(),
                    st.opaque,
                    st.unresolved_calls
                ));
                files.push(OutputFile::new(format!("{name}.c"), out.code));
            }
            if inputs.len() > 1 {
                files.push(OutputFile::new("_summary.txt", summary));
            }
            if files.is_empty() {
                return Err("no GTA VI script among the files".into());
            }
            Ok(files)
        }
    }

    openrage_plugin_sdk::export_plugin!(Decompiler);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_scripts() {
        assert_eq!(script_name("pack/story000/x/main.#script"), "main");
    }

    /// Decompiles every script in `$GTA6_SCRIPTS` (scripts extracted from your
    /// own copy of the game) into `$GTA6_OUT`:
    /// `GTA6_SCRIPTS=… GTA6_OUT=… cargo test -p gta6-decompiler -- --ignored`
    #[test]
    #[ignore]
    fn decompiles_extracted_scripts() {
        let dir = std::env::var("GTA6_SCRIPTS").expect("GTA6_SCRIPTS");
        let out = std::path::PathBuf::from(std::env::var("GTA6_OUT").expect("GTA6_OUT"));
        std::fs::create_dir_all(&out).unwrap();
        let mut paths = Vec::new();
        let mut stack = vec![std::path::PathBuf::from(dir)];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.to_string_lossy().ends_with(".#script") {
                    paths.push(p);
                }
            }
        }
        paths.sort();
        let scripts: Vec<_> =
            paths.iter().map(|p| (p.clone(), Script::parse(&std::fs::read(p).unwrap()).unwrap())).collect();
        let mut known = Known(scripts.iter().map(|(_, s)| (s.name_hash, signatures(s))).collect());
        let natives = natives::Natives::builtin();
        let (mut ins, mut opaque, mut unresolved, mut pops) = (0, 0, 0, 0);
        for (p, s) in &scripts {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            let o = decompile::decompile(s, &name, &natives, &mut known);
            ins += o.stats.instructions;
            opaque += o.stats.opaque;
            unresolved += o.stats.unresolved_calls;
            pops += o.code.matches("pop()").count();
            std::fs::write(out.join(format!("{}.c", script_name(&name))), o.code).unwrap();
        }
        eprintln!(
            "{} scripts, {ins} instructions, {opaque} not understood, {unresolved} calls not resolved, {pops} pop()",
            scripts.len()
        );
    }
}
