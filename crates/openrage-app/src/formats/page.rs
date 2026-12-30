//! The table as a page of the documentation: `docs/formats.md`.

use std::fmt::Write;

use super::{Format, GAMES, Preview, Row, Support, TABLE};

const START: &str = "\
# File types: what OpenRAGE can do with each

<!-- Written by `openrage formats --markdown`; do not edit. The table is in
crates/openrage-app/src/formats/table.rs. -->

Every file type of the games, by extension. The same kind of file has the same
name in every game. A file of any type can also be extracted and replaced as a
whole, with undo; that is not repeated here. The exceptions: scripts of GTA V
(they are stored encrypted, and a decrypted one is refused), files in the few
GTA V archives encrypted with AES, and in Red Dead Redemption 2 files outside
archives and those whose real name is not known, as the mod loader finds files
by name.

- **Shown as**: what the preview makes of it.
- **Export**: the formats it can be saved in.
- **Edit**: how its contents are changed in OpenRAGE itself. If the text or XML
  made from a file is longer than 4 MB, the window says so: export it, change it
  and import it again.
- **Import**: the formats its contents can be taken from again.
- **Support**: *full* (shown, and everything in it can be changed), *partial*
  (with the limit named), *view only*, or *bytes only*.

A PNG import also takes JPEG, TGA, BMP and WebP. Whether one particular file can
be written is only known when it is read; a file that cannot be written back
without loss is refused. Details and measurements are on the pages of the games:
[GTA IV](format-support-gta4.md), [GTA V](format-support-gta5.md),
[Red Dead Redemption 2](format-support-rdr2.md), [GTA VI](format-support-gta6.md).
";

/// The page, with a table for each game.
pub fn markdown() -> String {
    let mut out = START.to_owned();
    summary(&mut out);
    for (_, game) in GAMES {
        let _ = write!(out, "\n## {}\n\n", game.name());
        out.push_str("| Extension | Type | Shown as | Export | Edit | Import | Support | What is missing, and why |\n");
        out.push_str("|---|---|---|---|---|---|---|---|\n");
        for row in TABLE.iter().filter(|r| r.games.has(game)) {
            line(&mut out, row);
        }
    }
    out
}

/// How many extensions of each game are supported how far.
fn summary(out: &mut String) {
    out.push_str("\n| Extensions | Full | Partial | View only | Bytes only |\n|---|---|---|---|---|\n");
    for (_, game) in GAMES {
        let count = |support: Support| -> usize {
            let rows = TABLE.iter().filter(|r| r.games.has(game) && r.support() == support);
            rows.map(|r| r.extensions.len()).sum()
        };
        let [full, partial, view, bytes] = [Support::Full, Support::Partial, Support::View, Support::Bytes].map(count);
        let _ = writeln!(out, "| {} | {full} | {partial} | {view} | {bytes} |", game.name());
    }
}

fn line(out: &mut String, row: &Row) {
    let extensions: Vec<String> = row
        .extensions
        .iter()
        .map(|e| if e.is_empty() { "(no extension)".to_owned() } else { format!("`.{e}`") })
        .collect();
    let shown = if row.preview == Preview::Bytes { "–" } else { row.preview.name() };
    let edit = if row.edit == super::Edit::No { "–" } else { row.edit.name() };
    let _ = writeln!(
        out,
        "| {} | {} | {shown} | {} | {edit} | {} | {} | {} |",
        extensions.join(" "),
        row.kind.name,
        names(row.exports),
        names(row.imports),
        row.support().name(),
        row.limit,
    );
}

/// The formats in words, `–` for none.
pub fn names(formats: &[Format]) -> String {
    if formats.is_empty() {
        return "–".to_owned();
    }
    formats.iter().map(|f| f.name()).collect::<Vec<_>>().join(", ")
}
