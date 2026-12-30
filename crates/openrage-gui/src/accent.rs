//! The accent color (View → Accent color): the widget style's, OpenRAGE
//! orange (the logo's) or one of the user's choice. Every window gets it when
//! it opens and when it changes; it is saved in the settings as `accent`.
//! The text size (View → Text size) travels the same way.

use std::cell::Cell;

use slint::{Color, ComponentHandle};

use crate::Theme;

thread_local! {
    static CURRENT: Cell<(i32, Color)> = const { Cell::new((0, Color::from_rgb_u8(0xc2, 0x41, 0x0c))) };
    /// The text size (View → Text size), 1.0 = normal; saved as `text_size`.
    static TEXT_SCALE: Cell<f32> = const { Cell::new(1.0) };
    /// The file icons (View → File icons): colourful, or line drawings; saved as `icon_style`.
    static COLOUR_ICONS: Cell<bool> = const { Cell::new(true) };
    /// No animations (Settings → Appearance → Animations); saved as `reduce_motion`.
    static REDUCE_MOTION: Cell<bool> = const { Cell::new(false) };
}

/// Sets the text size (applying it is up to the caller, like the accent).
pub fn set_text_scale(scale: f32) {
    TEXT_SCALE.with(|c| c.set(scale.clamp(0.75, 1.6)));
}

/// Sets the file icons' style (applying it is up to the caller, like the accent).
pub fn set_colour_icons(on: bool) {
    COLOUR_ICONS.with(|c| c.set(on));
}

/// Turns the animations off or on (applying it is up to the caller, like the accent).
pub fn set_reduce_motion(on: bool) {
    REDUCE_MOTION.with(|c| c.set(on));
}

/// The file icons' style of the setting `icon_style` (colourful unless it says `line`).
pub fn colour_icons(setting: Option<&str>) -> bool {
    setting != Some("line")
}

/// The setting's text for the file icons' style.
pub fn icon_style(colourful: bool) -> &'static str {
    if colourful { "colour" } else { "line" }
}

/// The text size setting in percent.
pub fn text_size_setting() -> u32 {
    (TEXT_SCALE.with(Cell::get) * 100.0).round() as u32
}

/// Applies the current accent and text size to a window.
pub fn apply<T>(win: &T)
where
    T: ComponentHandle,
    for<'a> Theme<'a>: slint::Global<'a, T>,
{
    let (mode, color) = CURRENT.with(Cell::get);
    let theme = win.global::<Theme>();
    theme.set_accent_custom(color);
    theme.set_accent_mode(mode);
    theme.set_text_scale(TEXT_SCALE.with(Cell::get));
    theme.set_colour_icons(COLOUR_ICONS.with(Cell::get));
    theme.set_reduce_motion(REDUCE_MOTION.with(Cell::get));
}

/// Sets the current accent (applying it is up to the caller).
pub fn set(mode: i32, color: Color) {
    CURRENT.with(|c| c.set((mode, color)));
}

/// The setting's text: `orange`, `system` or `#rrggbb`.
pub fn to_setting(mode: i32, color: Color) -> String {
    match mode {
        0 => "system".to_owned(),
        2 => hex(color),
        _ => "orange".to_owned(),
    }
}

/// Reads the setting (the style's own accent when missing or unreadable).
pub fn from_setting(value: Option<&str>) -> (i32, Color) {
    let orange = Color::from_rgb_u8(0xc2, 0x41, 0x0c);
    match value {
        Some("orange") => (1, orange),
        Some(v) => parse_hex(v).map_or((0, orange), |c| (2, c)),
        None => (0, orange),
    }
}

/// `#rrggbb` as a Slint string (for the color dialog).
pub fn hex_string(c: Color) -> slint::SharedString {
    hex(c).into()
}

/// `#rrggbb`.
pub fn hex(c: Color) -> String {
    format!("#{:02x}{:02x}{:02x}", c.red(), c.green(), c.blue())
}

/// Parses `#rrggbb` or `rrggbb` (also `#rgb`).
pub fn parse_hex(s: &str) -> Option<Color> {
    let s = s.trim().trim_start_matches('#');
    let s = if s.len() == 3 { s.chars().flat_map(|c| [c, c]).collect::<String>() } else { s.to_owned() };
    if s.len() != 6 || !s.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(&s, 16).ok()?;
    Some(Color::from_rgb_u8((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip() {
        assert_eq!(parse_hex("#C2410C"), Some(Color::from_rgb_u8(0xc2, 0x41, 0x0c)));
        assert_eq!(parse_hex("f80"), Some(Color::from_rgb_u8(0xff, 0x88, 0x00)));
        assert_eq!(parse_hex("#12345"), None);
        let c = Color::from_rgb_u8(1, 2, 3);
        assert_eq!(from_setting(Some(&to_setting(2, c))), (2, c));
        assert_eq!(from_setting(Some("system")).0, 0);
        assert_eq!(from_setting(Some("orange")).0, 1);
        assert_eq!(from_setting(None).0, 0);
    }

    #[test]
    fn the_text_size_is_kept_within_its_limits_and_reported_in_percent() {
        set_text_scale(1.25);
        assert_eq!(text_size_setting(), 125);
        set_text_scale(0.1);
        assert_eq!(text_size_setting(), 75);
        set_text_scale(9.0);
        assert_eq!(text_size_setting(), 160);
        set_text_scale(1.0);
    }

    #[test]
    fn settings_are_written_as_their_mode_names_or_hex() {
        let c = Color::from_rgb_u8(0xab, 0xcd, 0xef);
        assert_eq!(to_setting(0, c), "system");
        assert_eq!(to_setting(1, c), "orange");
        assert_eq!(to_setting(2, c), "#abcdef");
        assert_eq!(to_setting(7, c), "orange");
        assert_eq!(hex(c), "#abcdef");
        assert_eq!(hex_string(c), "#abcdef");
    }

    #[test]
    fn a_setting_that_is_not_a_color_falls_back_to_the_system_accent() {
        assert_eq!(from_setting(Some("blue")).0, 0);
        assert_eq!(from_setting(Some("#12")).0, 0);
        assert_eq!(from_setting(Some("#abc")), (2, Color::from_rgb_u8(0xaa, 0xbb, 0xcc)));
        assert_eq!(from_setting(Some("orange")).1, Color::from_rgb_u8(0xc2, 0x41, 0x0c));
    }

    #[test]
    fn hex_parsing_trims_and_rejects_wrong_lengths_and_digits() {
        assert_eq!(parse_hex(" #00ff7f "), Some(Color::from_rgb_u8(0, 255, 127)));
        assert_eq!(parse_hex("00ff7f"), Some(Color::from_rgb_u8(0, 255, 127)));
        assert_eq!(parse_hex("#00ff7"), None);
        assert_eq!(parse_hex("#00ff7g"), None);
        assert_eq!(parse_hex(""), None);
    }

    #[test]
    fn applying_the_accent_sets_the_theme_of_the_window() {
        crate::test_env::headless();
        set(2, Color::from_rgb_u8(1, 2, 3));
        set_text_scale(1.5);
        let ui = crate::AppWindow::new().expect("window");
        apply(&ui);
        let theme = ui.global::<Theme>();
        assert_eq!(theme.get_accent_mode(), 2);
        assert_eq!(theme.get_accent_custom(), Color::from_rgb_u8(1, 2, 3));
        assert_eq!(theme.get_text_scale(), 1.5);
        assert!(theme.get_colour_icons());
        set(0, Color::from_rgb_u8(0xc2, 0x41, 0x0c));
        set_text_scale(1.0);
    }

    #[test]
    fn the_icon_style_is_colourful_unless_the_setting_says_line_and_reaches_the_window() {
        crate::test_env::headless();
        assert!(colour_icons(None) && colour_icons(Some("colour")) && !colour_icons(Some("line")));
        assert_eq!((icon_style(true), icon_style(false)), ("colour", "line"));
        set_colour_icons(false);
        let ui = crate::AppWindow::new().expect("window");
        apply(&ui);
        assert!(!ui.global::<Theme>().get_colour_icons());
        set_colour_icons(true);
        apply(&ui);
        assert!(ui.global::<Theme>().get_colour_icons());
    }

    #[test]
    fn the_surfaces_follow_the_system_theme_as_the_text_does() {
        use i_slint_core::{items::ColorScheme, window::WindowInner};
        crate::test_env::headless();
        let ui = crate::AppWindow::new().expect("window");
        let system = |scheme| WindowInner::from_pub(ui.window()).context().set_color_scheme(scheme);
        let look = || (ui.global::<Theme>().get_dark(), ui.global::<Theme>().get_text().red() > 128);
        for (mode, scheme, dark) in [
            (0, ColorScheme::Dark, true),
            (0, ColorScheme::Light, false),
            (1, ColorScheme::Dark, false),
            (2, ColorScheme::Light, true),
        ] {
            system(scheme);
            ui.set_theme_mode(mode);
            i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
            assert_eq!(look(), (dark, dark), "theme {mode} on a system that is {scheme:?}: surfaces, light text");
        }
        system(ColorScheme::Unknown);
    }

    #[test]
    fn reduced_motion_reaches_the_window_and_takes_the_time_out_of_the_transitions() {
        crate::test_env::headless();
        let ui = crate::AppWindow::new().expect("window");
        apply(&ui);
        let theme = ui.global::<Theme>();
        assert!(!theme.get_reduce_motion());
        assert!(theme.get_motion_fast() > 0 && theme.get_motion() > 0 && theme.get_motion_slow() > 0);
        assert!(theme.get_motion_slow() <= 200, "transitions stay short");
        set_reduce_motion(true);
        apply(&ui);
        assert!(theme.get_reduce_motion());
        assert_eq!((theme.get_motion_fast(), theme.get_motion(), theme.get_motion_slow()), (0, 0, 0));
        set_reduce_motion(false);
    }

    #[test]
    fn the_navigation_glides_when_it_folds() {
        use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};
        let ui = crate::test_env::main_window();
        set_reduce_motion(false);
        apply(&ui);
        ui.window().set_size(slint::LogicalSize::new(1200.0, 800.0));
        ui.show().expect("the testing backend shows the window");
        let width =
            || ElementHandle::find_by_accessible_label(&ui, "Areas").next().expect("the navigation bar").size().width;
        ui.set_nav_collapsed(true);
        mock_elapsed_time(std::time::Duration::from_millis(100));
        let halfway = width();
        mock_elapsed_time(std::time::Duration::from_millis(300));
        assert!(halfway > 52.0 && halfway < 192.0, "halfway through folding ({halfway})");
        assert_eq!(width(), 52.0);
        ui.hide().expect("hide");
    }

    #[test]
    fn a_page_rises_into_place_when_it_opens() {
        use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};
        let ui = crate::test_env::main_window();
        set_reduce_motion(false);
        apply(&ui);
        ui.window().set_size(slint::LogicalSize::new(1200.0, 800.0));
        ui.show().expect("the testing backend shows the window");
        ui.set_section(1);
        let heading = || {
            ElementHandle::find_by_accessible_label(&ui, "ModHub")
                .filter(|e| e.type_name().as_deref() == Some("Text") && e.absolute_position().x > 200.0)
                .map(|e| e.absolute_position().y)
                .next()
                .expect("the ModHub heading")
        };
        let start = heading();
        // The move starts after the first picture (a 16 ms timer).
        mock_elapsed_time(std::time::Duration::from_millis(20));
        mock_elapsed_time(std::time::Duration::from_millis(60));
        let moving = heading();
        mock_elapsed_time(std::time::Duration::from_millis(400));
        let end = heading();
        assert!(start > moving && moving > end, "the page rises ({start} -> {moving} -> {end})");
        ui.hide().expect("hide");
    }
}
