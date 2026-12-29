//! Red Dead Redemption 2 shader databases (`.fxdb`): list their shaders and write their code.

use crate::*;
use rage_rpf::fxdb;

pub(crate) fn cmd_shaders(file: &Path, names: &[String], out: Option<&Path>) -> Result<()> {
    let data = std::fs::read(file).with_context(|| format!("cannot read {}", file.display()))?;
    let all = fxdb::shaders(&data);
    if all.is_empty() {
        anyhow::bail!("{}: no shader found; is it a .fxdb shader database?", file.display());
    }
    // a number picks a shader by its index, anything else by a part of its name
    let wanted = |s: &fxdb::Shader| {
        names.is_empty() || names.iter().any(|n| n.parse().map_or_else(|_| s.name.contains(n), |i: usize| i == s.index))
    };
    if let Some(dir) = out {
        std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    }
    let mut failed = 0;
    for shader in all.iter().filter(|s| wanted(s)) {
        let Some(dir) = out else {
            outln!("{:>6}  {}", shader.index, shader.name);
            continue;
        };
        let Some(code) = shader.code() else {
            eprintln!("{} {}: cannot read its code", shader.index, shader.name);
            failed += 1;
            continue;
        };
        let extension = match code.get(..4) {
            Some(b"DXBC") => "dxbc",
            Some([0x03, 0x02, 0x23, 0x07]) => "spv",
            _ => "bin",
        };
        let path = dir.join(format!("{}.{extension}", shader.file_stem()));
        std::fs::write(&path, &code).with_context(|| format!("cannot write {}", path.display()))?;
        outln!("{} {} bytes", path.display(), code.len());
    }
    if failed > 0 {
        anyhow::bail!("{failed} shader(s) could not be read");
    }
    Ok(())
}
