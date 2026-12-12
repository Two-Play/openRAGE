//! The cards of the asset page and their preview pictures: rendered with a
//! mod, made on this computer, or shipped with the program.

use super::*;

/// The pictures of `category` made on this computer, by file name.
pub(super) fn cached_names(category: Category) -> HashSet<String> {
    let Some(dir) = thumbs::cache_root().map(|r| r.join(GAME).join(category.key())) else { return HashSet::new() };
    let Ok(entries) = std::fs::read_dir(dir) else { return HashSet::new() };
    entries.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()
}

pub(super) fn cached_file(category: Category, name: &str) -> Option<PathBuf> {
    Some(thumbs::cache_root()?.join(relative(category, name))).filter(|p| p.is_file())
}

pub(super) fn embedded(category: Category, name: &str) -> Option<&'static [u8]> {
    static BY_PATH: OnceLock<HashMap<&'static str, &'static [u8]>> = OnceLock::new();
    BY_PATH.get_or_init(|| EMBEDDED.iter().copied().collect()).get(relative(category, name).as_str()).copied()
}

/// The preview picture of an asset: rendered with its mod (while a mod
/// changes it), else made on this computer, else shipped.
pub(super) fn picture(v: &Asset, modded: bool) -> Option<Image> {
    let (category, name) = (v.category, v.name.as_str());
    let own = modded.then(|| modded_file(v)).flatten().or_else(|| cached_file(category, name));
    let cached = own.and_then(|f| std::fs::read(f).ok());
    let data = cached.as_deref().or_else(|| embedded(category, name))?;
    let p = openrage_app::pictures::decode("picture.webp", data).ok()?;
    Some(Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&p.rgba, p.width, p.height)))
}

/// The cards of the shown assets. Pictures are decoded when a card comes
/// into view, and only the recent ones are kept.
pub(super) struct CardModel {
    list: Arc<Vec<Asset>>,
    shown: Rc<Vec<usize>>,
    mods: Option<Arc<openrage_app::assets::modded::Mods>>,
    pictures: RefCell<HashMap<usize, Option<Image>>>,
    notify: ModelNotify,
}

/// Pictures kept decoded at most.
const KEPT_PICTURES: usize = 240;

impl CardModel {
    pub(super) fn new(
        list: Arc<Vec<Asset>>,
        shown: Rc<Vec<usize>>,
        mods: Option<Arc<openrage_app::assets::modded::Mods>>,
    ) -> Self {
        Self { list, shown, mods, pictures: RefCell::default(), notify: ModelNotify::default() }
    }

    fn picture(&self, index: usize, modded: bool) -> Option<Image> {
        let mut cache = self.pictures.borrow_mut();
        if cache.len() > KEPT_PICTURES {
            cache.clear();
        }
        cache.entry(index).or_insert_with(|| picture(&self.list[index], modded)).clone()
    }
}

impl Model for CardModel {
    type Data = AssetCard;

    fn row_count(&self) -> usize {
        self.shown.len()
    }

    fn row_data(&self, row: usize) -> Option<AssetCard> {
        let index = *self.shown.get(row)?;
        let v = &self.list[index];
        let modded = mod_time(self.mods.as_deref(), v).is_some();
        let picture = self.picture(index, modded);
        Some(AssetCard {
            name: v.name.as_str().into(),
            title: v.title.as_str().into(),
            class: v.class.as_str().into(),
            info: v.info.as_str().into(),
            has_picture: picture.is_some(),
            picture: picture.unwrap_or_default(),
            modded,
        })
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}
