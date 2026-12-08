//! Bundled interface translations. Game text-search languages are independent.

use crate::AppWindow;

/// Stable settings values; index zero follows the system language.
pub(crate) fn setting(index: i32) -> Option<&'static str> {
    match index {
        1 => Some("en"),
        2 => Some("de"),
        _ => None,
    }
}

fn index(setting: Option<&str>) -> i32 {
    match setting {
        Some("en") => 1,
        Some("de") => 2,
        _ => 0,
    }
}

/// Match regional locales too; unsupported system languages use English.
fn language(setting: Option<&str>, locale: Option<&str>) -> &'static str {
    match setting {
        Some("en") => "en",
        Some("de") => "de",
        _ => {
            let base = locale.unwrap_or("").split(['-', '_', '.', '@']).next().unwrap_or("");
            if base.eq_ignore_ascii_case("de") { "de" } else { "en" }
        }
    }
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
        assert_eq!(language(Some("obsolete"), Some("de_DE")), "de");
        for i in 0..3 {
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
        settings.invoke_ui_language_changed(1);
        assert!(ElementHandle::find_by_accessible_label(&settings, "Language").next().is_some());
        assert!(ElementHandle::find_by_accessible_label(&other, "Language").next().is_some());
        assert_eq!(crate::with_app(|a| a.cfg.ui_language.clone()).as_deref(), Some("en"));
    }
}
