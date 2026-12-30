use super::*;
use crate::util::test_support::*;
use openrage_app::oiv::{PackageBuilder, PackageFormat};
use rage_mods::{Change, ChangeKind};
use slint::Model as _;

fn change(vpath: &str, kind: ChangeKind, size: u64) -> Change {
    Change { vpath: vpath.into(), kind, is_dir: false, size }
}

fn sample_changes() -> Vec<Change> {
    vec![
        change("update/update.rpf/common/data/a.meta", ChangeKind::Modified, 10),
        change("scripts/readme.txt", ChangeKind::NewFile, 5),
        change("update/update.rpf/common/data/b.meta", ChangeKind::Added, 20),
        change("update/x64/dlcpacks/cars/dlc.rpf", ChangeKind::NewFile, 2048),
        change("x64a.rpf/levels/old.ydr", ChangeKind::Removed, 0),
    ]
}

/// What the wizard's window shows.
fn shown() -> OivCreateView {
    window().expect("the wizard's window").get_view()
}

/// A wizard for the GTA V test game whose changes are `changes`, on the changes step.
fn with_changes(game: &Path, changes: Vec<Change>) -> Wizard {
    let mut w = Wizard::new(Some(game.to_path_buf()));
    assert!(w.next());
    let (id, _) = w.start_load().expect("the changes are looked for");
    w.load_done(id, Ok(changes));
    w
}

#[test]
fn changes_are_grouped_by_their_top_level_file() {
    assert_eq!(group_of("update/update.rpf/common/data/a.meta"), "update/update.rpf");
    assert_eq!(group_of("x64a.rpf/levels/x.rpf/y.ydr"), "x64a.rpf");
    assert_eq!(group_of("update/x64/dlcpacks/cars/dlc.rpf"), "update/x64/dlcpacks/cars/dlc.rpf");
    assert_eq!(group_of("scripts/readme.txt"), "scripts/readme.txt");
    let sel = Selection::new(sample_changes());
    let keys: Vec<&str> = sel.groups.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(keys, ["update/update.rpf", "scripts/readme.txt", "update/x64/dlcpacks/cars/dlc.rpf", "x64a.rpf"]);
    assert_eq!(sel.groups[0].1, [0, 2]);
    assert_eq!(sel.count(), 5, "everything is chosen at first");
    let rows = sel.rows();
    let labels: Vec<String> = rows.iter().map(|r| r.label.to_string()).collect();
    assert_eq!(
        labels,
        [
            "update/update.rpf",
            "common/data/a.meta",
            "common/data/b.meta",
            "scripts/readme.txt",
            "update/x64/dlcpacks/cars/dlc.rpf",
            "x64a.rpf",
            "levels/old.ydr"
        ]
    );
    assert!(rows[0].group && rows[0].checked && rows[0].kind == -1 && rows[0].size == "2/2");
    assert!(rows[1].indented && !rows[1].group && rows[1].index == 0);
    assert_eq!(rows[1].kind, 5, "modified");
    assert!(!rows[3].group && !rows[3].indented, "a loose file is one row");
    assert_eq!((rows[3].index, rows[3].kind), (1, 0));
}

#[test]
fn items_groups_and_everything_can_be_toggled() {
    let mut sel = Selection::new(sample_changes());
    sel.toggle_item(2);
    assert_eq!(sel.count(), 4);
    let rows = sel.rows();
    assert!(!rows[0].checked, "not every change of the group is chosen");
    assert_eq!(rows[0].size, "1/2");
    sel.toggle_group(0);
    assert_eq!(sel.count(), 5, "a partly chosen group is chosen whole");
    sel.toggle_group(0);
    assert_eq!(sel.count(), 3);
    assert!(sel.chosen_changes().iter().all(|c| !c.vpath.starts_with("update/update.rpf/")));
    sel.set_all(false);
    assert_eq!(sel.count(), 0);
    sel.set_all(true);
    assert_eq!(sel.count(), 5);
    sel.toggle_group(99);
    sel.toggle_item(99);
    assert_eq!(sel.count(), 5);
}

#[test]
fn the_mods_folder_is_the_default_source_with_gta_v() {
    let s = game_folder();
    let game = game_path(&s);
    let w = Wizard::new(Some(game.clone()));
    assert_eq!(w.source, Source::Mods);
    assert!(w.can_next());
    assert_eq!(Step::shown(Source::Mods).len(), 4);
    let mut w = Wizard::new(None);
    assert_eq!(w.source, Source::Folder);
    assert!(!w.can_next(), "no folder chosen");
    w.choose_mods();
    assert_eq!(w.source, Source::Folder, "no game to take changes from");
    w.choose_folder(PathBuf::from("/mods/My pack"));
    assert!(w.can_next());
    assert_eq!(w.details.info.name, "My pack", "named after the folder");
    assert!(w.next());
    assert_eq!(w.step, Step::Details, "a folder skips choosing changes");
    assert_eq!(Step::Details.back(Source::Folder), Some(Step::Source));
}

#[test]
fn clicking_the_folder_card_chooses_it_before_a_folder_is_picked() {
    let s = game_folder();
    let mut w = Wizard::new(Some(game_path(&s)));
    assert_eq!(view(&w).source, Source::Mods as i32);
    w.choose_folder_source();
    let v = view(&w);
    assert_eq!((v.source, v.folder.as_str()), (Source::Folder as i32, ""), "chosen without a folder");
    assert!(!v.can_next, "Next waits for the folder");
    assert_eq!(Step::shown(w.source).len(), 3, "no changes step for a folder");
    w.choose_mods();
    assert_eq!(view(&w).source, Source::Mods as i32, "the first card can be chosen again");
    w.choose_folder_source();
    w.choose_folder(PathBuf::from("/mods/My pack"));
    let v = view(&w);
    assert_eq!((v.source, v.folder.as_str()), (Source::Folder as i32, "/mods/My pack"));
    assert!(v.can_next);
}

#[test]
fn the_wizard_opens_in_a_window_of_its_own() {
    let s = game_folder();
    install_app(Some(&game_path(&s)));
    let ui = headless();
    assert!(!is_open());
    open(&ui);
    assert!(is_open());
    let win = window().expect("the wizard's window");
    assert!(win.window().is_visible());
    assert_eq!(win.get_overlay_folder(), ui.get_overlay_folder());
    action(&ui, "source", 1);
    assert_eq!(shown().source, Source::Folder as i32);
    assert!(!shown().can_next);
    action(&ui, "source", 0);
    assert_eq!(shown().source, Source::Mods as i32);
    // Opening it again only brings it to the front: the choice stays.
    action(&ui, "source", 1);
    open(&ui);
    assert_eq!(shown().source, Source::Folder as i32);
    // Closing the window cancels.
    win.window().dispatch_event(slint::platform::WindowEvent::CloseRequested);
    assert!(!is_open());
    assert!(with_wizard(|_| ()).is_none());
    open(&ui);
    assert_eq!(shown().source, Source::Mods as i32, "a fresh wizard");
}

#[test]
fn the_window_stays_open_while_saving() {
    let s = game_folder();
    install_app(Some(&game_path(&s)));
    let ui = headless();
    open(&ui);
    with_wizard(|w| w.running = true);
    let win = window().expect("the wizard's window");
    win.window().dispatch_event(slint::platform::WindowEvent::CloseRequested);
    assert!(is_open());
    action(&ui, "cancel", 0);
    assert!(is_open(), "cancel waits for the save");
}

#[test]
fn what_a_closed_wizard_still_had_running_does_not_reach_the_next() {
    let s = game_folder();
    let mut closed = Wizard::new(Some(game_path(&s)));
    let running = closed.still_open();
    assert!(closed.next());
    let (old, _) = closed.start_load().expect("a search starts");
    assert!(running());
    drop(closed);
    assert!(!running(), "the search can stop");

    let mut w = Wizard::new(Some(game_path(&s)));
    assert!(w.next());
    let (id, _) = w.start_load().expect("a search starts");
    w.load_progress(old, 3, 10, "update/update.rpf".into());
    w.load_done(old, Ok(sample_changes()));
    assert!(matches!(w.changes, Changes::Loading { done: 0, .. }), "the changes of the closed wizard");
    w.load_done(id, Ok(Vec::new()));
    assert!(matches!(w.changes, Changes::Ready(_)));
}

#[test]
fn the_changes_step_needs_a_chosen_change() {
    let s = game_folder();
    let game = game_path(&s);
    let mut w = Wizard::new(Some(game.clone()));
    assert!(w.next());
    assert_eq!(w.step, Step::Changes);
    let (id, from) = w.start_load().expect("a search starts");
    assert_eq!(from, game);
    assert!(w.start_load().is_none(), "already looking");
    assert!(!w.can_next());
    w.load_progress(id, 3, 10, "update/update.rpf".into());
    let v = view(&w);
    assert!(v.loading);
    assert_eq!((v.load_done, v.load_total, v.load_current.as_str()), (3, 10, "update/update.rpf"));
    w.load_done(id + 1, Ok(Vec::new()));
    assert!(matches!(w.changes, Changes::Loading { .. }), "an older search's result is dropped");
    w.load_done(id, Ok(Vec::new()));
    assert!(!w.can_next(), "no changes");
    let v = view(&w);
    assert!(v.changes_ready && v.change_count == 0);

    let mut w = with_changes(&game, sample_changes());
    assert!(w.can_next());
    w.selection_mut().expect("ready").set_all(false);
    assert!(!w.can_next());
    w.selection_mut().expect("ready").toggle_item(1);
    let v = view(&w);
    assert_eq!((v.change_count, v.selected_count), (5, 1));
    assert_eq!(v.rows.row_count(), 7);
    assert!(w.next());
    assert_eq!(w.step, Step::Details);
    let Some(Job::Mods { changes, .. }) = w.job() else { panic!("the changes go in") };
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].vpath, "scripts/readme.txt");
}

#[test]
fn a_failed_search_is_shown() {
    let s = game_folder();
    let mut w = Wizard::new(Some(game_path(&s)));
    w.next();
    let (id, _) = w.start_load().expect("started");
    w.load_done(id, Err("no mods folder".into()));
    assert_eq!(view(&w).load_error, "no mods folder");
    assert!(!w.can_next());
}

#[test]
fn the_details_are_checked() {
    let mut d = Details::new("Pack");
    d.info.author.clear();
    assert_eq!(d.problem(), Some(DetailsProblem::Author));
    assert!(d.edit("author", "Me"));
    assert_eq!(d.problem(), None);
    d.edit("version", "one");
    assert_eq!(d.problem(), Some(DetailsProblem::Version));
    d.edit("version", "1.2 Beta");
    assert_eq!(d.problem(), None);
    d.edit("name", "  ");
    assert_eq!(d.problem(), Some(DetailsProblem::Name));
    d.edit("name", " Pack ");
    d.set_icon("icon.jpg".into(), b"JFIF".to_vec());
    assert_eq!(d.problem(), Some(DetailsProblem::Icon));
    assert_eq!(d.view().problem, DetailsProblem::Icon as i32);
    d.set_icon("icon.png".into(), b"\x89PNG\r\n".to_vec());
    assert_eq!(d.problem(), None);
    assert_eq!(d.view().icon, "icon.png");
    d.remove_icon();
    assert!(d.info.icon.is_none() && d.view().icon.is_empty());
    assert!(!d.edit("licence", "x"), "not a field of the form");
    d.edit("large-description", "Line 1\nLine 2\n\n");
    let info = d.package_info();
    assert_eq!((info.name.as_str(), info.large_description.as_str()), ("Pack", "Line 1\nLine 2"));
}

#[test]
fn the_last_author_is_offered_again() {
    assert_eq!(Details::new("a").info.author, "");
    remember_author(" Someone ");
    let d = Details::new("b");
    assert_eq!((d.info.author.as_str(), d.info.version.as_str()), ("Someone", "1.0"));
}

#[test]
fn package_file_names_are_safe() {
    assert_eq!(package_file_name("My pack 1.0"), "My pack 1.0.oiv");
    assert_eq!(package_file_name("a/b:c*?"), "a_b_c__.oiv");
    assert_eq!(package_file_name("  "), "package.oiv");
    assert_eq!(package_file_name("..."), "package.oiv");
    assert_eq!(with_oiv_extension(PathBuf::from("/out/x")), PathBuf::from("/out/x.oiv"));
    assert_eq!(with_oiv_extension(PathBuf::from("/out/x.OIV")), PathBuf::from("/out/x.OIV"));
    assert_eq!(with_oiv_extension(PathBuf::from("/out/my.pack")), PathBuf::from("/out/my.pack.oiv"));
}

#[test]
fn the_summary_waits_for_the_package() {
    let s = game_folder();
    let mut w = with_changes(&game_path(&s), sample_changes());
    assert!(w.start_prepare().is_none(), "only on the summary");
    w.next();
    w.edit_details("name", "Pack");
    w.edit_details("author", "Me");
    assert!(w.next());
    assert_eq!(w.step, Step::Summary);
    let (id, info, job) = w.start_prepare().expect("put together");
    assert_eq!(info.name, "Pack");
    assert!(matches!(job, Job::Mods { ref changes, .. } if changes.len() == 5));
    assert!(view(&w).preparing && !w.can_next());
    let prepared = Prepared { builder: Arc::new(PackageBuilder::new(info)), count: 5, warnings: vec!["w".into()] };
    w.prepare_done(id, Ok(prepared));
    assert!(w.can_next());
    let v = view(&w);
    assert_eq!((v.prepared_count, v.prepare_warnings.as_str()), (5, "w"));
    // Changing the details puts the package together again.
    w.edit_details("description", "Short");
    assert!(!w.can_next());
    let (second, ..) = w.start_prepare().expect("again");
    w.prepare_done(id, Err("old".into()));
    assert!(matches!(w.prepared, PrepareState::Preparing));
    w.prepare_done(second, Err("broken".into()));
    assert_eq!(view(&w).prepare_error, "broken");
    assert!(!w.can_next());
    w.running = true;
    assert!(!w.back());
}

/// A GTA V game whose mods folder changes `common.rpf` and adds a loose file.
fn modded_game(s: &Scratch) -> PathBuf {
    let game = game_path(s);
    let ops = [("data/hello.txt".to_owned(), Op::Set(b"changed".to_vec()))];
    install::apply(&game, None, "common.rpf", &ops, "edit").expect("changed");
    s.write("game/mods/scripts/readme.txt", b"loose");
    game
}

#[test]
fn a_package_is_made_from_the_changes_of_the_mods_folder() {
    let s = game_folder();
    let game = modded_game(&s);
    let changes = mod_changes(&game, None, &mut |_, _, _| true).expect("changes");
    let mut w = with_changes(&game, changes);
    let rows = view(&w).rows;
    let labels: Vec<String> = rows.iter().map(|r| r.label.to_string()).collect();
    assert!(labels.contains(&"common.rpf".to_owned()) && labels.contains(&"data/hello.txt".to_owned()), "{labels:?}");
    w.next();
    w.edit_details("name", "Hello");
    w.edit_details("author", "Tester");
    w.next();
    let (_, info, job) = w.start_prepare().expect("ready");
    let prepared = prepare(info, PackageFormat::New, &job, None).expect("put together");
    assert_eq!(prepared.count, 2);
    let out = s.path().join("hello.oiv");
    let bytes = prepared.builder.write(&out).expect("written");
    assert!(bytes > 0);
    let package = openrage_app::oiv::Package::open(&out).expect("a package");
    assert_eq!((package.metadata.name.as_str(), package.metadata.author.as_str()), ("Hello", "Tester"));
}

#[test]
fn a_package_is_made_from_a_folder() {
    let s = game_folder();
    s.write("src/common.rpf/data/new.txt", b"new");
    let mut w = Wizard::new(Some(game_path(&s)));
    w.choose_folder(s.path().join("src"));
    w.next();
    w.edit_details("author", "Tester");
    w.next();
    let (_, info, job) = w.start_prepare().expect("ready");
    assert_eq!(info.name, "src");
    let prepared = prepare(info.clone(), PackageFormat::New, &job, None).expect("put together");
    assert_eq!(prepared.count, 1);
    assert!(prepared.builder.assembly().expect("script").contains("new.txt"));
    std::fs::create_dir_all(s.path().join("empty")).expect("folder");
    let empty = Job::Folder { folder: s.path().join("empty"), game: None };
    assert!(prepare(info, PackageFormat::New, &empty, None).is_err());
}

#[test]
fn the_wizard_saves_a_package_and_closes() {
    let s = game_folder();
    let game = modded_game(&s);
    install_app(Some(&game));
    let ui = headless();
    open(&ui);
    assert!(is_open());
    let v = shown();
    assert!(v.can_mods && v.source == 0 && v.can_next);
    // The search runs in the background; here its result is handed in directly.
    let changes = mod_changes(&game, None, &mut |_, _, _| true).expect("changes");
    with_wizard(|w| {
        w.next();
        let (id, _) = w.start_load().expect("started");
        w.load_done(id, Ok(changes));
    });
    refresh();
    let v = shown();
    assert_eq!((v.step, v.change_count, v.selected_count), (Step::Changes as i32, 2, 2));
    action(&ui, "all", 0);
    assert!(!shown().can_next);
    action(&ui, "all", 1);
    action(&ui, "next", 0);
    assert_eq!(shown().step, Step::Details as i32);
    details_edited("name", "Hello");
    details_edited("author", "Tester");
    assert!(shown().can_next);
    // Next starts putting the package together in the background; done here directly.
    with_wizard(|w| assert!(w.next()));
    let (id, info, job) = with_wizard(Wizard::start_prepare).flatten().expect("ready");
    let prepared = prepare(info, PackageFormat::New, &job, None).map_err(|e| e.to_string());
    with_wizard(|w| w.prepare_done(id, prepared));
    refresh();
    let v = shown();
    assert!(v.step == Step::Summary as i32 && v.can_next && v.prepared_count == 2);
    let out = s.path().join("hello.oiv");
    let builder = with_wizard(|w| match &w.prepared {
        PrepareState::Ready(p) => p.builder.clone(),
        _ => panic!("prepared"),
    })
    .expect("open");
    finish_save(&ui, &out, builder.write(&out));
    assert!(!is_open());
    let status = ui.get_status().to_string();
    assert!(status.starts_with("Saved OpenIV package Hello 1.0:") && status.contains("2 change(s)"), "{status}");
    assert_eq!(Details::new("next").info.author, "Tester", "the author is remembered");
}

#[test]
fn a_failed_save_stays_in_the_wizard() {
    let s = game_folder();
    install_app(Some(&game_path(&s)));
    let ui = headless();
    open(&ui);
    with_wizard(|w| w.running = true);
    finish_save(&ui, Path::new("/nowhere/x.oiv"), Err(anyhow::anyhow!("disk full")));
    assert!(is_open());
    let v = shown();
    assert!(!v.running);
    assert_eq!(v.error, "Saving the package failed: disk full");
    action(&ui, "cancel", 0);
    assert!(!is_open());
}

#[test]
fn saving_waits_for_a_running_task_and_can_be_tried_again() {
    let s = game_folder();
    let game = modded_game(&s);
    install_app(Some(&game));
    let ui = headless();
    open(&ui);
    let changes = mod_changes(&game, None, &mut |_, _, _| true).expect("changes");
    with_wizard(|w| {
        w.next();
        let (id, _) = w.start_load().expect("started");
        w.load_done(id, Ok(changes));
        w.next();
    });
    details_edited("name", "Hello");
    details_edited("author", "Tester");
    with_wizard(|w| assert!(w.next()));
    let (id, info, job) = with_wizard(Wizard::start_prepare).flatten().expect("ready");
    let prepared = prepare(info, PackageFormat::New, &job, None).map_err(|e| e.to_string());
    with_wizard(|w| w.prepare_done(id, prepared));
    let out = s.path().join("hello.oiv");
    set_busy(&ui, true, "Installing…".into());
    save(&ui, out.clone());
    assert_eq!(ui.get_status(), mods_ui::WAIT_FOR_TASK);
    let state = with_wizard(|w| (w.running, w.error.clone())).expect("open");
    assert_eq!(state, (false, mods_ui::WAIT_FOR_TASK.to_owned()));
    assert!(shown().can_next, "the button stays usable");
    assert!(!out.exists());
}

#[test]
fn the_old_format_is_offered_for_gta_iv_only() {
    let s = Scratch::new("oiv-create-gta4");
    s.write("game/GTAIV.exe", b"exe");
    s.write("src/pc/data/cdimages/scripts.img/new.sco", b"new");
    let mut w = Wizard::new(Some(s.path().join("game")));
    assert_eq!(w.source, Source::Mods, "the update folder can be the source");
    let v = view(&w);
    assert_eq!((v.game.as_str(), v.old_format_offered, v.old_format), ("GTA IV", true, false));
    w.set_old_format(true);
    w.choose_folder(s.path().join("src"));
    w.next();
    w.edit_details("author", "Tester");
    w.next();
    let (_, info, job) = w.start_prepare().expect("ready");
    let script = prepare(info, w.format(), &job, None).expect("put together").builder.assembly().expect("script");
    assert!(script.contains("<package version=\"1.1\">") && script.contains("archive:open"), "{script}");
    // The folders tell the game by themselves; GTA V has no old format even when it was asked for.
    let mut w = Wizard::new(None);
    w.set_old_format(true);
    assert_eq!((view(&w).old_format_offered, w.format()), (false, PackageFormat::New));
    w.choose_folder(s.path().join("src"));
    assert_eq!((view(&w).old_format_offered, w.format()), (true, PackageFormat::Old));
}

#[test]
fn a_game_without_packages_is_told_that_only_a_folder_can_be_packed() {
    let s = Scratch::new("oiv-create-other");
    for (program, name) in [("RDR2.exe", "RDR2"), ("game_scarlett_master.exe", "GTA VI")] {
        s.write(&format!("{name}/{program}"), b"");
        let w = Wizard::new(Some(s.path().join(name)));
        let v = view(&w);
        assert_eq!((v.other_game.as_str(), v.can_mods, v.source), (name, false, Source::Folder as i32));
    }
    s.write("v/GTA5.exe", b"");
    let v = view(&Wizard::new(Some(s.path().join("v"))));
    assert_eq!((v.other_game.as_str(), v.can_mods), ("", true));
    assert_eq!(view(&Wizard::new(None)).other_game, "", "no game is open");
}
