//! `openrage formats`: what every file type is and what can be done with it.

use openrage_app::formats::{self, Row};

use crate::*;

/// Lists the file types of the game called `id` (of every game without it), or writes the page of the documentation.
pub(crate) fn cmd_formats(id: Option<&str>, markdown: bool) -> Result<()> {
    if markdown {
        print!("{}", formats::markdown());
        return Ok(());
    }
    let known = || formats::GAMES.map(|(id, _)| id).join(", ");
    let wanted = id.map(|id| formats::game(id).with_context(|| format!("no game called {id} (one of: {})", known())));
    let wanted = wanted.transpose()?;
    let mut rows = Rows::start();
    for (id, game) in formats::GAMES.into_iter().filter(|(_, game)| wanted.is_none_or(|w| w == *game)) {
        for row in formats::TABLE.iter().filter(|r| r.games.has(game)) {
            for extension in row.extensions {
                rows.row(|| line(id, extension, row), value(id, extension, row));
            }
        }
    }
    rows.finish();
    Ok(())
}

fn line(game: &str, extension: &str, row: &Row) -> String {
    let extension = if extension.is_empty() { "(none)".to_owned() } else { format!(".{extension}") };
    let mut line = format!(
        "{game:<6} {extension:<11} {:<24} shown: {:<17} export: {:<23} edit: {:<10} import: {:<23} {}",
        row.kind.name,
        row.preview.name(),
        formats::names(row.exports),
        row.edit.name(),
        formats::names(row.imports),
        row.support().name(),
    );
    if !row.limit.is_empty() {
        line.push_str(&format!(" - {}", row.limit));
    }
    line
}

fn value(game: &str, extension: &str, row: &Row) -> serde_json::Value {
    let keys = |list: &[formats::Format]| list.iter().map(|f| f.key()).collect::<Vec<_>>();
    serde_json::json!({
        "game": game,
        "extension": extension,
        "type": row.kind.name,
        "meaning": row.kind.meaning,
        "category": row.kind.category.icon(),
        "preview": row.preview.name(),
        "export": keys(row.exports),
        "edit": row.edit.name(),
        "import": keys(row.imports),
        "support": row.support().name(),
        "limit": row.limit,
    })
}
