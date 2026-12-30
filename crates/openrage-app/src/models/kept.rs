//! Texture dictionaries read a short while ago, kept while a map is shown:
//! its models are read one after the other and mostly share them.

use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};

use rage_formats::ytd::TextureDictionary;

/// How many bytes of textures are kept at most.
const BUDGET: usize = 384 << 20;

/// How many while pictures are made. More saves no time there, and what is kept between the models that come and go
/// scatters the memory: a gigabyte more after a thousand pictures.
const BUDGET_PICTURES: usize = 64 << 20;

thread_local! {
    /// How many bytes this thread leaves kept.
    static LIMIT: Cell<usize> = const { Cell::new(BUDGET) };
    /// How wide and high the textures read on this thread are at most; 0: as they are, and not kept.
    static SIDE: Cell<u32> = const { Cell::new(0) };
}

/// From now on the dictionaries this thread reads have textures of at most
/// `side` pixels, and are kept (up to a fixed size) after they were read.
pub fn keep_small_on_this_thread(side: u32) {
    SIDE.set(side);
}

/// Runs `f` with the dictionaries it reads kept and as [`keep_small_on_this_thread`] makes them.
pub(crate) fn with_small_textures<R>(side: u32, f: impl FnOnce() -> R) -> R {
    let before = (SIDE.replace(side), LIMIT.replace(BUDGET_PICTURES));
    let result = f();
    SIDE.set(before.0);
    LIMIT.set(before.1);
    result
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

/// The dictionary of this `key` as `read` gives it; on a thread that keeps small ones, the kept one or `read`'s with
/// smaller textures, and of them only those that are `wanted`: the shared ones have hundreds, a model uses a few.
pub(super) fn dictionary(
    key: &str,
    wanted: impl Fn(&str) -> bool,
    read: impl FnOnce() -> Option<TextureDictionary>,
) -> Option<TextureDictionary> {
    match SIDE.get() {
        0 => read(),
        side => {
            let kept = small(key, side, read)?;
            Some(only(&kept, wanted))
        }
    }
}

fn only(dictionary: &TextureDictionary, wanted: impl Fn(&str) -> bool) -> TextureDictionary {
    TextureDictionary {
        textures: dictionary.textures.iter().filter(|t| wanted(&t.name)).cloned().collect(),
        errors: Vec::new(),
        layout: dictionary.layout,
        version: dictionary.version,
        root: Vec::new(),
        stored: Vec::new(),
    }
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
    small(key, side, read).map(|d| (*d).clone())
}

/// The kept dictionary of this `key`, or `read`'s with textures of at most `side`, which is then kept.
fn small(key: &str, side: u32, read: impl FnOnce() -> Option<TextureDictionary>) -> Option<Arc<TextureDictionary>> {
    let key = format!("{side}|{key}");
    let known = kept().by_key.get(&key).cloned();
    if known.is_some() {
        return known;
    }
    let mut dictionary = read()?;
    dictionary.textures = dictionary.textures.iter().map(|t| super::lean::smaller(t, side)).collect();
    let dictionary = Arc::new(dictionary);
    kept().put(&key, &dictionary, LIMIT.get());
    Some(dictionary)
}

#[cfg(test)]
mod tests {
    use rage_formats::texture::Texture;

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

    #[test]
    fn pictures_get_the_wanted_textures_of_a_kept_dictionary() {
        let read = || {
            let mut d = (*of(16)).clone();
            d.textures.push(Texture { name: "zz_wanted".to_owned(), ..d.textures[0].clone() });
            Some(d)
        };
        let names = |d: Option<TextureDictionary>| d.unwrap().textures.into_iter().map(|t| t.name).collect::<Vec<_>>();
        let wanted = |name: &str| name == "zz_wanted";
        assert_eq!(names(dictionary("zz_some", wanted, read)).len(), 2, "all of them outside of pictures");
        with_small_textures(64, || {
            assert_eq!(names(dictionary("zz_some", wanted, read)), ["zz_wanted"]);
            assert_eq!(names(dictionary("zz_some", |_| true, || None)).len(), 2, "kept, and whole");
        });
    }
}
