//! Values of materials as text, as they are shown and typed.

use super::*;

/// What is drawn in each bucket, as far as it is the same in all games.
pub const BUCKETS: [&str; 4] = ["solid", "see-through", "decals", "cutout"];

/// A number, `-` where the file has none.
pub fn number(v: f32) -> String {
    if v.is_nan() { "-".to_owned() } else { v.to_string() }
}

/// A value as [`change`] reads it.
pub fn show(value: &Value) -> String {
    match value {
        Value::Numbers(numbers) => numbers.iter().map(|&v| number(v)).collect::<Vec<_>>().join(" "),
        Value::Texture { name, .. } => name.clone().unwrap_or_default(),
    }
}

/// The change that gives the parameter `param`, the `index`th of its material, the value written in `text`:
/// numbers between spaces, commas or semicolons (those left out at the end stay), or the name of a texture
/// (nothing, or `none`: no texture).
pub fn change(index: usize, param: &Param, text: &str) -> Result<Change> {
    let text = text.trim();
    let old = match &param.value {
        Value::Texture { .. } => {
            let name = Some(text).filter(|t| !t.is_empty() && !t.eq_ignore_ascii_case("none"));
            return Ok(Change::Texture(index, name.map(str::to_owned)));
        }
        Value::Numbers(old) => old,
    };
    let words: Vec<&str> = text.split([' ', ',', ';', '\t']).filter(|w| !w.is_empty()).collect();
    ensure!(!words.is_empty(), "{}: a number is missing", param.name);
    ensure!(words.len() <= old.len(), "{} has {} numbers, not {}", param.name, old.len(), words.len());
    let mut new = old.clone();
    for (word, v) in words.into_iter().zip(&mut new) {
        // A place without a number that stays without one.
        if word == "-" && v.is_nan() {
            continue;
        }
        *v = word.parse().ok().filter(|v: &f32| v.is_finite()).with_context(|| format!("{word} is not a number"))?;
    }
    Ok(Change::Numbers(index, new))
}

/// The draw bucket written as its number or as in [`BUCKETS`].
pub fn bucket(text: &str) -> Result<u8> {
    let named = BUCKETS.iter().position(|b| b.eq_ignore_ascii_case(text.trim())).map(|b| b as u8);
    let bucket = named.or_else(|| text.trim().parse().ok().filter(|b| *b < 8));
    bucket.with_context(|| format!("{text} is not a draw bucket: 0 to 7, or {}", BUCKETS.join(", ")))
}
