use super::*;
use crate::test_env::main_window;

fn release(tag: &str) -> Release {
    Release {
        tag: tag.to_owned(),
        version: Version::parse(tag).unwrap(),
        prerelease: false,
        page: "https://example.test/release".to_owned(),
        notes: String::new(),
        assets: Vec::new(),
    }
}

#[test]
fn settings_show_the_saved_choices_and_the_version() {
    let ui = main_window();
    with_app(|a| {
        a.cfg.update_check = Some(false);
        a.cfg.update_prereleases = Some(true);
    });
    wire_update(&ui);
    assert!(!ui.get_update_check());
    assert!(ui.get_update_prereleases());
    assert_eq!(ui.get_update_version(), format!("This is OpenRAGE {}.", env!("CARGO_PKG_VERSION")));
    assert_eq!(ui.get_update_text(), "", "no notice before a check");
}

#[test]
fn a_test_build_is_told_about_a_new_version_but_not_updated() {
    // The test program is no release download: it can only be told.
    let ui = main_window();
    offer(&ui, release("v99.0.0"));
    let text = ui.get_update_text().to_string();
    assert!(text.starts_with("OpenRAGE 99.0.0 is available (you have "), "{text}");
    assert!(text.contains("update it the way you installed it"), "{text}");
    assert!(!ui.get_update_can_install());
    assert_eq!(ui.get_update_state(), OFFERED);
    assert_eq!(found().map(|(r, _)| r.tag), Some("v99.0.0".to_owned()));
}

#[test]
fn closing_the_notice_after_installing_skips_no_version() {
    let ui = main_window();
    offer(&ui, release("v99.0.0"));
    ui.set_update_state(INSTALLED);
    dismiss(&ui);
    assert_eq!(ui.get_update_text(), "");
    assert_eq!(with_app(|a| a.cfg.update_skip.clone()), None, "only a version on offer is skipped");
}
