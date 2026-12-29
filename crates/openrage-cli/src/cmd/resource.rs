//! Red Dead Redemption 2 loose resource files (`RSC8`): take them apart and put them together.

use crate::*;
use rage_rpf::rpf8::LooseResource;

/// The file next to the pages that holds the header words.
fn meta_path(raw: &Path) -> PathBuf {
    let mut name = raw.as_os_str().to_owned();
    name.push(".json");
    PathBuf::from(name)
}

fn read(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))
}

fn write(path: &Path, data: &[u8]) -> Result<()> {
    std::fs::write(path, data).with_context(|| format!("cannot write {}", path.display()))
}

fn refuse_input(input: &Path, out: &Path) -> Result<()> {
    let same = matches!((std::fs::canonicalize(input), std::fs::canonicalize(out)), (Ok(a), Ok(b)) if a == b);
    if same {
        anyhow::bail!("--out is the input file: give another path, the original is never overwritten");
    }
    Ok(())
}

fn unpack(file: &Path, out: &Path) -> Result<()> {
    let meta = meta_path(out);
    refuse_input(file, out)?;
    refuse_input(file, &meta)?;
    let res = LooseResource::read(&read(file)?).context("not an RDR2 resource file (RSC8), or a damaged one")?;
    write(out, &res.pages)?;
    let json = serde_json::json!({
        "version": res.info,
        "virtualFlags": res.virtual_flags,
        "physicalFlags": res.physical_flags,
    });
    write(&meta, format!("{json:#}\n").as_bytes())?;
    outln!("wrote {} ({} bytes) and {}", out.display(), res.pages.len(), meta.display());
    Ok(())
}

fn word(meta: &serde_json::Value, key: &str) -> Result<u32> {
    let value = meta.get(key).and_then(serde_json::Value::as_u64).and_then(|v| u32::try_from(v).ok());
    value.with_context(|| format!("the header file has no 32-bit number \"{key}\""))
}

/// The header in the file `meta`, with no pages yet.
fn header(meta: &Path) -> Result<LooseResource> {
    let text = read(meta)?;
    // some editors and shells start a text file with a byte order mark
    let text = text.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&text);
    let json: serde_json::Value = serde_json::from_slice(text).with_context(|| format!("{}", meta.display()))?;
    Ok(LooseResource {
        info: word(&json, "version")?,
        virtual_flags: word(&json, "virtualFlags")?,
        physical_flags: word(&json, "physicalFlags")?,
        pages: Vec::new(),
    })
}

fn pack(raw: &Path, out: &Path, meta: Option<&Path>, no_oodle: bool) -> Result<()> {
    let meta = meta.map_or_else(|| meta_path(raw), Path::to_path_buf);
    refuse_input(raw, out)?;
    refuse_input(&meta, out)?;
    let res = LooseResource { pages: read(raw)?, ..header(&meta)? };
    let file = res.write(!no_oodle).with_context(|| {
        format!("{} is {} bytes, the flags ask for {}", raw.display(), res.pages.len(), res.pages_len())
    })?;
    write(out, &file)?;
    outln!("wrote {} ({} bytes)", out.display(), file.len());
    Ok(())
}

pub(crate) fn cmd_resource(cmd: &ResourceCommand) -> Result<()> {
    match cmd {
        ResourceCommand::Unpack { file, out } => unpack(file, out),
        ResourceCommand::Pack { raw, out, meta, no_oodle } => pack(raw, out, meta.as_deref(), *no_oodle),
    }
}
