//! Bundled interface translations. Game text-search languages are independent.

use crate::AppWindow;

/// Order matches the settings selector. Append new languages to keep indices stable.
const LANGUAGES: &[&str] = &["en", "de", "es"];

/// Stable settings values; index zero follows the system language.
pub(crate) fn setting(index: i32) -> Option<&'static str> {
    let index = usize::try_from(index.checked_sub(1)?).ok()?;
    LANGUAGES.get(index).copied()
}

fn index(setting: Option<&str>) -> i32 {
    LANGUAGES.iter().position(|language| Some(*language) == setting).map_or(0, |i| i as i32 + 1)
}

/// Match regional locales too; unsupported system languages use English.
fn language(setting: Option<&str>, locale: Option<&str>) -> &'static str {
    if let Some(language) = setting.and_then(|setting| LANGUAGES.iter().find(|language| **language == setting)) {
        return language;
    }
    let base = locale.unwrap_or("").split(['-', '_', '.', '@']).next().unwrap_or("");
    LANGUAGES.iter().find(|language| base.eq_ignore_ascii_case(language)).copied().unwrap_or("en")
}

/// Call after constructing a Slint component, which initializes the translation bundle.
/// Slint invalidates all translated bindings, including those in existing secondary windows.
pub(crate) fn apply(ui: &AppWindow, setting: Option<&str>) {
    let locale = sys_locale::get_locale();
    let language = language(setting, locale.as_deref());
    if let Err(error) = slint::select_bundled_translation(language) {
        log::error!("Could not select interface language {language}: {error}");
        return;
    }
    ui.set_ui_language_index(index(setting));
    crate::file_types::load_texts(ui);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::test_support::{headless, install_app};

    #[test]
    fn regional_locales_and_explicit_preferences() {
        for locale in ["de", "de_DE.UTF-8", "de-AT", "DE_ch@euro"] {
            assert_eq!(language(None, Some(locale)), "de");
            assert_eq!(language(Some("en"), Some(locale)), "en");
        }
        for locale in [None, Some("C"), Some("fr_FR"), Some("en-US")] {
            assert_eq!(language(None, locale), "en");
            assert_eq!(language(Some("de"), locale), "de");
        }
        for locale in ["es", "es_ES.UTF-8", "es-MX", "ES_ar@euro"] {
            assert_eq!(language(None, Some(locale)), "es");
            assert_eq!(language(Some("en"), Some(locale)), "en");
            assert_eq!(language(Some("es"), Some("de-DE")), "es");
        }
        assert_eq!(setting(-1), None);
        assert_eq!(setting(99), None);
        assert_eq!(language(Some("obsolete"), Some("de_DE")), "de");
        for i in 0..=LANGUAGES.len() as i32 {
            assert_eq!(index(setting(i)), i);
        }
    }

    #[test]
    fn language_changes_reach_existing_and_new_windows_without_changing_game_language() {
        use i_slint_backend_testing::ElementHandle;
        use slint::ComponentHandle;

        install_app(None);
        let ui = headless();
        crate::callbacks::wire_callbacks(&ui);
        let game_language = crate::with_app(|a| a.language.clone());
        crate::settings_ui::open(&ui, 0);
        let settings = crate::settings_ui::window().expect("settings window");
        settings.invoke_ui_language_changed(2);
        assert_eq!((ui.get_ui_language_index(), settings.get_ui_language_index()), (2, 2));
        assert_eq!(crate::with_app(|a| a.cfg.ui_language.clone()).as_deref(), Some("de"));
        assert_eq!(crate::with_app(|a| a.language.clone()), game_language);
        assert!(ElementHandle::find_by_accessible_label(&settings, "Sprache").next().is_some());
        let other = crate::SettingsWindow::new().expect("new window");
        other.show().unwrap();
        assert!(ElementHandle::find_by_accessible_label(&other, "Sprache").next().is_some());
        settings.invoke_ui_language_changed(3);
        assert_eq!((ui.get_ui_language_index(), settings.get_ui_language_index()), (3, 3));
        assert_eq!(crate::with_app(|a| a.cfg.ui_language.clone()).as_deref(), Some("es"));
        assert!(ElementHandle::find_by_accessible_label(&settings, "Idioma").next().is_some());
        assert!(ElementHandle::find_by_accessible_label(&other, "Idioma").next().is_some());
        assert_eq!(crate::with_app(|a| a.language.clone()), game_language);
        settings.invoke_ui_language_changed(1);
        assert!(ElementHandle::find_by_accessible_label(&settings, "Language").next().is_some());
        assert!(ElementHandle::find_by_accessible_label(&other, "Language").next().is_some());
        assert_eq!(crate::with_app(|a| a.cfg.ui_language.clone()).as_deref(), Some("en"));
    }
}
