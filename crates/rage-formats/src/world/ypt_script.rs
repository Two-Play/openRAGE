//! The text form of a Red Dead Redemption 2 particle file (`.ypt`): one `set` line per keyframe list, and
//! script lines to rename, copy and change rules. Used by `openrage ypt` and by the text editor of the GUI.

use crate::world::ypt_edit::{EditError, KeyEdit, Kind, Ypt};
use crate::world::ypt_model::{self, Key};
use rage_resource::Resource;

fn fmt_keys(keys: &[Key]) -> String {
    keys.iter()
        .map(|k| format!("{}:{}", k.time, k.value.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(",")))
        .collect::<Vec<_>>()
        .join(";")
}

/// `set` lines for every keyframe list, so that an export can be edited and applied again.
pub fn export(model: &ypt_model::ParticleModel) -> String {
    let mut out = format!(
        "# {}.ypt: change values, or add lines such as `rename OLD NEW` and `clone effect OLD NEW`, then import it\n",
        model.name
    );
    for e in &model.effects {
        out.push_str(&format!("# effect {}\n", e.name));
        for ev in &e.events {
            let n = |i: Option<usize>, names: &[&str]| i.map(|i| names[i].to_owned()).unwrap_or_else(|| "?".into());
            let em: Vec<&str> = model.emitters.iter().map(|x| x.name.as_str()).collect();
            let pa: Vec<&str> = model.particles.iter().map(|x| x.name.as_str()).collect();
            out.push_str(&format!("#   event: emitter {} / particle {}\n", n(ev.emitter, &em), n(ev.particle, &pa)));
        }
    }
    for em in &model.emitters {
        let mut seen = std::collections::HashMap::new();
        for l in em.keyframes.iter().filter(|l| !l.keys.is_empty()) {
            let i = seen.entry(l.name.clone()).or_insert(0usize);
            out.push_str(&format!("set emitter {} {}#{}={}\n", em.name, l.name, i, fmt_keys(&l.keys)));
            *i += 1;
        }
    }
    for p in &model.particles {
        let mut seen = std::collections::HashMap::new();
        for l in p.behaviours.iter().flat_map(|b| &b.keyframes).filter(|l| !l.keys.is_empty()) {
            let i = seen.entry(l.name.clone()).or_insert(0usize);
            out.push_str(&format!("set particle {} {}#{}={}\n", p.name, l.name, i, fmt_keys(&l.keys)));
            *i += 1;
        }
    }
    out
}

fn kind(word: &str) -> Result<Kind, EditError> {
    match word {
        "emitter" => Ok(Kind::Emitters),
        "particle" => Ok(Kind::Particles),
        "effect" => Ok(Kind::Effects),
        _ => Err(EditError(format!("'{word}': expected emitter, particle or effect"))),
    }
}

/// Runs one script line on the file. Returns a short report.
pub fn run_line(y: &mut Ypt, line: &str) -> Result<String, EditError> {
    let w: Vec<&str> = line.split_whitespace().collect();
    match w.as_slice() {
        ["set", k, rule, spec] => run_set(y, k, rule, spec),
        ["rename" | "asset", ..] => run_name(y, &w, line),
        ["clone", ..] => run_copy(y, &w, line),
        ["remove" | "shader" | "technique" | "texture", ..] => run_look(y, &w, line),
        _ => unknown(line),
    }
}

fn unknown(line: &str) -> Result<String, EditError> {
    Err(EditError(format!("cannot understand '{line}'")))
}

fn run_set(y: &mut Ypt, k: &str, rule: &str, spec: &str) -> Result<String, EditError> {
    let kind = kind(k)?;
    let off = y.find(kind, rule)?;
    let n = y.edit_keys(kind, off, &KeyEdit::parse(spec)?)?;
    Ok(format!("{n} keys"))
}

fn run_name(y: &mut Ypt, w: &[&str], line: &str) -> Result<String, EditError> {
    match w {
        ["rename", old, new] => {
            let (s, h) = y.rename(old, new)?;
            Ok(format!("{s} strings, {h} hashes"))
        }
        ["asset", new] => y.rename_asset(new).map(|_| "asset renamed".into()),
        _ => unknown(line),
    }
}

fn run_copy(y: &mut Ypt, w: &[&str], line: &str) -> Result<String, EditError> {
    match w {
        ["clone", k @ ("emitter" | "particle"), src, new] => {
            y.clone_rule(kind(k)?, src, new)?;
            Ok("cloned".into())
        }
        // clone effect SRC NEW [EVENT:EMITTER:PARTICLE ...]  (EMITTER or PARTICLE may be `-` to keep it)
        ["clone", "effect", src, new, repoint @ ..] => {
            let repoint = repoint.iter().map(|item| parse_repoint(item)).collect::<Result<Vec<_>, _>>()?;
            y.clone_effect(src, new, &repoint)?;
            Ok("effect cloned".into())
        }
        _ => unknown(line),
    }
}

/// `EVENT:EMITTER:PARTICLE`, a `-` keeping the rule the event has.
fn parse_repoint(item: &str) -> Result<(usize, Option<String>, Option<String>), EditError> {
    let parts: Vec<&str> = item.split(':').collect();
    let [event, emitter, particle] = parts.as_slice() else {
        return Err(EditError(format!("'{item}': expected EVENT:EMITTER:PARTICLE")));
    };
    let event = event.parse().map_err(|_| EditError(format!("bad event index in '{item}'")))?;
    let name = |s: &str| (s != "-").then(|| s.to_owned());
    Ok((event, name(emitter), name(particle)))
}

fn run_look(y: &mut Ypt, w: &[&str], line: &str) -> Result<String, EditError> {
    match w {
        ["remove", rule, class] => {
            let off = y.find(Kind::Particles, rule)?;
            y.remove_behaviour(off, class).map(|n| format!("{n} behaviours removed"))
        }
        ["shader", rule, name, values] => {
            let off = y.find(Kind::Particles, rule)?;
            let v: Result<Vec<f32>, _> = values.split(',').map(str::parse::<f32>).collect();
            y.set_shader_var(off, name, &v.map_err(|_| EditError(format!("bad values '{values}'")))?)
                .map(|_| "set".into())
        }
        ["technique", rule, name] => {
            let off = y.find(Kind::Particles, rule)?;
            y.set_technique(off, name);
            Ok("set".into())
        }
        ["texture", name] => {
            y.register_texture(name).map(|new| if new { "registered" } else { "already known" }.into())
        }
        _ => unknown(line),
    }
}

/// The file after the edits in `text` (an [`export`], changed by the user, with script lines added): only the
/// lines that are not in the export of the file itself are run, so unchanged values are not written again. `None` if
/// there are no such lines.
pub fn apply_text(res: &Resource, text: &str) -> Result<Option<Resource>, EditError> {
    let model = ypt_model::parse(res).map_err(|e| EditError(e.to_string()))?;
    let known: std::collections::HashSet<String> = export(&model).lines().map(|l| l.trim().to_owned()).collect();
    let lines = text.lines().map(str::trim).enumerate().filter(|(_, l)| !l.is_empty() && !l.starts_with('#'));
    let new: Vec<(usize, &str)> = lines.filter(|(_, l)| !known.contains(*l)).collect();
    if new.is_empty() {
        return Ok(None);
    }
    let mut y = Ypt::new(res)?;
    for (at, line) in new {
        run_line(&mut y, line).map_err(|e| EditError(format!("line {}: {line}: {e}", at + 1)))?;
    }
    Ok(Some(y.to_resource()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::ypt_model::tests::sample;

    #[test]
    fn an_unchanged_export_changes_nothing_and_an_edited_line_is_applied() {
        let res = sample();
        let model = ypt_model::parse(&res).unwrap();
        let text = export(&model);
        assert!(apply_text(&res, &text).unwrap().is_none());

        let line =
            text.lines().find(|l| l.starts_with("set emitter emit ptxEmitterRule:m_spawnRateOverTimeKFP")).unwrap();
        let edited = text.replace(line, "set emitter emit ptxEmitterRule:m_spawnRateOverTimeKFP#0=0:7,8,0,0");
        let out = apply_text(&res, &edited).unwrap().unwrap();
        let m = ypt_model::parse(&out).unwrap();
        let keys = &m.emitters[0].keyframes.iter().find(|k| k.name.ends_with("m_spawnRateOverTimeKFP")).unwrap().keys;
        assert_eq!(keys[0].value, [7.0, 8.0, 0.0, 0.0]);
        let refused = apply_text(&res, "# a\nset emitter nope x=1").err().unwrap().to_string();
        assert!(refused.starts_with("line 2: set emitter nope"), "{refused}");
    }

    #[test]
    fn rename_and_copy_lines_run() {
        let res = sample();
        let out = apply_text(&res, "rename emit emix\n").unwrap().unwrap();
        let m = ypt_model::parse(&out).unwrap();
        assert_eq!(m.emitters[0].name, "emix");
    }
}
