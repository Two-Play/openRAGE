//! Texture dictionaries read a short while ago, kept while a map is shown:
//! its models are read one after the other and mostly share them.

use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};

use rage_formats::ytd::TextureDictionary;

/// How many bytes of textures are kept at most.
const BUDGET: usize = 384 << 20;

thread_local! {
    /// How wide and high the textures read on this thread are at most; 0: as they are, and not kept.
    static SIDE: Cell<u32> = const { Cell::new(0) };
}

/// From now on the dictionaries this thread reads have textures of at most
/// `side` pixels, and are kept (up to a fixed size) after they were read.
pub fn keep_small_on_this_thread(side: u32) {
    SIDE.set(side);
}

#[derive(Default)]
struct Kept {
    by_key: HashMap<String, Arc<TextureDictionary>>,
    order: VecDeque<String>,
    bytes: usize,
}

fn size(d: &TextureDictionary) -> usize {
    d.textures.iter().map(|t| t.data.len()).sum()
}

impl Kept {
    fn put(&mut self, key: &str, dictionary: &Arc<TextureDictionary>, budget: usize) {
        if self.by_key.insert(key.to_owned(), Arc::clone(dictionary)).is_none() {
            self.order.push_back(key.to_owned());
            self.bytes += size(dictionary);
        }
        while self.bytes > budget {
            let Some(oldest) = self.order.pop_front() else { break };
            let gone = self.by_key.remove(&oldest);
            self.bytes -= gone.map_or(0, |d| size(&d));
        }
    }
}

fn kept() -> std::sync::MutexGuard<'static, Kept> {
    static KEPT: OnceLock<Mutex<Kept>> = OnceLock::new();
    KEPT.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// The dictionary of this `key` as `read` gives it; on a thread that keeps
/// small ones, the kept one or `read`'s with smaller textures.
pub(super) fn dictionary(key: &str, read: impl FnOnce() -> Option<TextureDictionary>) -> Option<TextureDictionary> {
    dictionary_at(key, SIDE.get(), read)
}

/// The dictionary of this `key` as `read` gives it (`side` 0), or the kept
/// one or `read`'s with textures of at most `side`.
pub fn dictionary_at(
    key: &str,
    side: u32,
    read: impl FnOnce() -> Option<TextureDictionary>,
) -> Option<TextureDictionary> {
    if side == 0 {
        return read();
    }
    let key = format!("{side}|{key}");
    let known = kept().by_key.get(&key).cloned();
    if let Some(known) = known {
        return Some((*known).clone());
    }
    let mut dictionary = read()?;
    dictionary.textures = dictionary.textures.iter().map(|t| super::lean::smaller(t, side)).collect();
    kept().put(&key, &Arc::new(dictionary.clone()), BUDGET);
    Some(dictionary)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(bytes: usize) -> Arc<TextureDictionary> {
        let mut texture = crate::models::lean::tests::texture(1, 1);
        texture.data = vec![0; bytes];
        Arc::new(TextureDictionary {
            textures: vec![texture],
            errors: Vec::new(),
            layout: rage_formats::ytd::Layout::Rdr2,
            version: 0,
            root: Vec::new(),
            stored: Vec::new(),
        })
    }

    #[test]
    fn the_oldest_dictionaries_go_when_there_are_too_many_bytes() {
        let mut kept = Kept::default();
        kept.put("a", &of(60), 100);
        kept.put("b", &of(30), 100);
        kept.put("b", &of(30), 100);
        assert_eq!((kept.bytes, kept.order.len()), (90, 2));
        kept.put("c", &of(50), 100);
        assert_eq!(kept.bytes, 80);
        assert!(!kept.by_key.contains_key("a") && kept.by_key.contains_key("b") && kept.by_key.contains_key("c"));
    }
}
