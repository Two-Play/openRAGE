//! Red Dead Redemption 2 particle files (`.ypt`): show, export and apply edits to loose files.

use crate::*;
use rage_formats::ypt_edit::Ypt;
use rage_formats::ypt_model;
use rage_formats::ypt_script::{export, run_line};

fn load(path: &Path) -> Result<(Vec<u8>, rage_resource::Resource)> {
    let data = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    let res = rage_rpf::rpf8::parse_resource_file(&data)
        .context("not an RDR2 resource file (RSC8, uncompressed or Oodle)")?;
    Ok((data, res))
}

fn show(file: &Path) -> Result<()> {
    let (_, res) = load(file)?;
    let m = ypt_model::parse(&res)?;
    outln!(
        "{}: {} effects, {} emitters, {} particle rules",
        m.name,
        m.effects.len(),
        m.emitters.len(),
        m.particles.len()
    );
    for e in &m.effects {
        outln!("effect {}", e.name);
        for ev in &e.events {
            let em = ev.emitter.map(|i| m.emitters[i].name.as_str()).unwrap_or("?");
            let pa = ev.particle.map(|i| m.particles[i].name.as_str()).unwrap_or("?");
            outln!("  event: emitter {em} / particle {pa}");
        }
    }
    Ok(())
}

/// Runs the lines that are not empty or comments; a report for each.
fn run_script(y: &mut Ypt, lines: &[String]) -> Result<Vec<String>> {
    let mut reports = Vec::new();
    for line in lines.iter().map(|l| l.trim()).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let report = run_line(y, line).map_err(|e| anyhow::anyhow!("{line}: {e}"))?;
        reports.push(format!("{line}: {report}"));
    }
    Ok(reports)
}

/// Whether both paths lead to the same file, however they are written.
fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// The lines of the script file, then the ones given one by one.
fn script_lines(script: Option<&Path>, op: &[String]) -> Result<Vec<String>> {
    let mut lines: Vec<String> = Vec::new();
    if let Some(s) = script {
        lines.extend(std::fs::read_to_string(s)?.lines().map(str::to_owned));
    }
    lines.extend(op.iter().cloned());
    Ok(lines)
}

/// The edited file, with the header of the file it was read from.
fn packed(original: &[u8], y: &Ypt, no_oodle: bool) -> Result<Vec<u8>> {
    let raw =
        rage_rpf::rpf8::resource_file_with_pages(original, &y.to_resource()).context("cannot write the resource")?;
    if no_oodle {
        return Ok(raw);
    }
    rage_rpf::rpf8::oodle_stored_resource_file(&raw).context("cannot pack the resource")
}

fn apply(file: &Path, out: &Path, script: Option<&Path>, op: &[String], no_oodle: bool) -> Result<()> {
    if same_file(file, out) {
        anyhow::bail!("--out is the input file: give another path, the original is never overwritten");
    }
    let (data, res) = load(file)?;
    let mut y = Ypt::new(&res)?;
    let reports = run_script(&mut y, &script_lines(script, op)?)?;
    let file_out = packed(&data, &y, no_oodle)?;
    std::fs::write(out, &file_out)?;
    // printed after the file is written: a closed pipe ends the program
    for report in reports {
        outln!("{report}");
    }
    outln!("wrote {} ({} bytes)", out.display(), file_out.len());
    Ok(())
}

pub(crate) fn cmd_ypt(cmd: &YptCommand) -> Result<()> {
    match cmd {
        YptCommand::Show { file } => show(file),
        YptCommand::Export { file } => {
            let (_, res) = load(file)?;
            outln!("{}", export(&ypt_model::parse(&res)?).trim_end());
            Ok(())
        }
        YptCommand::Apply { file, out, script, op, no_oodle } => apply(file, out, script.as_deref(), op, *no_oodle),
    }
}
