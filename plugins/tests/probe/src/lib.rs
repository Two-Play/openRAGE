//! Test plugin: each input's file name says what to do, its data is the
//! argument. Exercises the host's limits and checks.

use openrage_plugin_sdk::prelude::*;
use openrage_plugin_sdk::{file_name, host};

struct Probe;

impl Plugin for Probe {
    fn preview(vpath: String, data: Vec<u8>) -> Result<Preview, String> {
        log(Level::Info, format!("previewing {vpath}"));
        println!("stdout line");
        let ext = vpath.rsplit('.').next().unwrap_or_default();
        Ok(match ext {
            "tree" => Preview::tree(vec![TreeNode::new(None, "root", ""), TreeNode::new(Some(0), "child", "1")]),
            "table" => Preview::table(vec!["a".into(), "b".into()], vec![vec!["1".into(), "2".into()]]),
            "image" => Preview::image(2, 2, vec![255; 16]),
            "badimage" => Preview::image(2, 2, vec![255; 3]),
            // A triangle pointing at a vertex that does not exist.
            "badmodel" => {
                use openrage_plugin_sdk::bindings::openrage::plugin::types::{Material, Mesh, Model};
                let material =
                    Material { name: "m".into(), texture: String::new(), color: (1.0, 1.0, 1.0, 1.0), image: None };
                let mesh = Mesh {
                    part: String::new(),
                    positions: vec![0.0; 6],
                    normals: Vec::new(),
                    uvs: Vec::new(),
                    indices: vec![0, 1, 2],
                    material: 0,
                };
                Preview {
                    info: Vec::new(),
                    view: Some(View::Model(Model { meshes: vec![mesh], materials: vec![material] })),
                }
            }
            _ => Preview::text(format!("{} bytes", data.len())).with("Size", data.len()),
        })
    }

    fn run_action(action: String, inputs: Vec<Input>) -> Result<Vec<OutputFile>, String> {
        if action != "run" && action != "modify" {
            return Err(format!("unknown action {action:?}"));
        }
        let mut out = Vec::new();
        for input in inputs {
            if let Some(file) = probe(&input)? {
                out.push(file);
            }
        }
        Ok(out)
    }
}

/// Runs the probe the input's file name names, with its data as argument.
fn probe(input: &Input) -> Result<Option<OutputFile>, String> {
    let arg = String::from_utf8_lossy(&input.data).into_owned();
    let name = file_name(&input.vpath);
    if let Some(file) = host_read(name, &input.vpath, &arg)? {
        return Ok(Some(file));
    }
    if host_write(name, &arg)? {
        return Ok(None);
    }
    misbehave(name)
}

/// Probes that read through the host and return what they got.
fn host_read(name: &str, vpath: &str, arg: &str) -> Result<Option<OutputFile>, String> {
    let file = match name {
        "read" => read(arg),
        "list" => list(arg),
        "game" => Ok(OutputFile::new("game.txt", format!("{:?}", host::current_game()))),
        "xml" => xml(arg),
        "model.ydr" => model(vpath, arg),
        _ => return Ok(None),
    };
    Ok(Some(file?))
}

fn read(arg: &str) -> Result<OutputFile, String> {
    Ok(OutputFile::new("read.bin", host::read_file(arg)?))
}

fn list(arg: &str) -> Result<OutputFile, String> {
    let names: Vec<String> = host::list_dir(arg)?.into_iter().map(|e| e.name).collect();
    Ok(OutputFile::new("list.txt", names.join("\n")))
}

/// The XML of the metadata file named in the argument.
fn xml(arg: &str) -> Result<OutputFile, String> {
    Ok(OutputFile::new("xml.txt", host::load_xml(arg.trim())?))
}

/// Loads the model it was handed, then the one named in the argument.
fn model(vpath: &str, arg: &str) -> Result<OutputFile, String> {
    let own = host::load_model(vpath)?;
    let mut text = format!("own: {} meshes", own.meshes.len());
    if !arg.is_empty() {
        let other = host::load_model(arg.trim())?;
        text.push_str(&format!(", other: {} meshes", other.meshes.len()));
    }
    Ok(OutputFile::new("model.txt", text))
}

/// Probes that write game files; `false` if `name` is none of them.
fn host_write(name: &str, arg: &str) -> Result<bool, String> {
    let written = match name {
        "write" => write_twice(arg),
        // Writes "written by probe" to the path given as argument.
        "write-to" => host::write_mod_file(arg.trim(), b"written by probe"),
        "write-escape" => host::write_mod_file("../outside.txt", b"x"),
        "write-then-fail" => write_then_fail(),
        _ => return Ok(false),
    };
    written?;
    Ok(true)
}

/// Writes the argument into a game file, twice (the last one counts).
fn write_twice(arg: &str) -> Result<(), String> {
    host::write_mod_file("a.rpf/x.txt", b"first")?;
    host::write_mod_file("a.rpf/x.txt", arg.as_bytes())?;
    Ok(())
}

fn write_then_fail() -> Result<(), String> {
    host::write_mod_file("a.rpf/x.txt", b"x")?;
    Err("failed after writing".into())
}

/// Probes that test the host's limits: escaping paths, looking around the
/// sandbox, panicking, running forever, eating memory.
fn misbehave(name: &str) -> Result<Option<OutputFile>, String> {
    match name {
        "escape" => Ok(Some(OutputFile::new("../escape.txt", "x"))),
        "env" => Ok(Some(env())),
        "panic" => panic!("probe panicked"),
        "spin" => spin(),
        "alloc" => alloc(),
        other => Err(format!("unknown probe {other:?}")),
    }
}

fn env() -> OutputFile {
    let vars: Vec<String> = std::env::vars().map(|(k, _)| k).collect();
    let files = std::fs::read_dir("/").map(|d| d.count()).unwrap_or(0);
    OutputFile::new("env.txt", format!("vars={} root-entries={files}", vars.len()))
}

fn spin() -> ! {
    let mut n: u64 = 0;
    loop {
        n = std::hint::black_box(n.wrapping_add(1));
    }
}

fn alloc() -> ! {
    let mut hog: Vec<Vec<u8>> = Vec::new();
    loop {
        hog.push(vec![1; 64 << 20]);
        std::hint::black_box(&hog);
    }
}

openrage_plugin_sdk::export_plugin!(Probe);
