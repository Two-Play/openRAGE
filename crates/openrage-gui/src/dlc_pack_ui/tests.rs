use super::*;
use crate::util::test_support::*;
use openrage_app::dlc_pack::Plan;
use slint::Model as _;

/// A wizard for the GTA V test game, named `name`.
fn named(game: &Path, name: &str) -> Wizard {
    let mut w = Wizard::new(Some(game.to_path_buf()));
    w.set_name(name);
    w
}

/// What the wizard's window shows.
fn shown() -> DlcPackView {
    window().expect("the wizard's window").get_view()
}

fn ready_plan() -> PlanState {
    PlanState::Ready(Plan { files: vec![(PathBuf::from("/src/a.ydr"), "x64/a.rpf/a.ydr".into())], ..Plan::default() })
}

#[test]
fn an_empty_pack_skips_the_content_step() {
    assert_eq!(Step::shown(Kind::Empty, false), [Step::Name, Step::Kind, Step::Options, Step::Summary]);
    assert_eq!(Step::shown(Kind::Vehicles, false).len(), 5);
    assert_eq!(Step::Kind.next(Kind::Empty, false), Some(Step::Options));
    assert_eq!(Step::Kind.next(Kind::Stream, false), Some(Step::Content));
    assert_eq!(Step::Options.back(Kind::Empty, false), Some(Step::Kind));
    assert_eq!(Step::Options.back(Kind::Vehicles, false), Some(Step::Content));
    assert_eq!(Step::Name.back(Kind::Empty, false), None);
    assert_eq!(Step::Summary.next(Kind::Empty, false), None);
}

#[test]
fn a_package_gets_a_details_step() {
    assert_eq!(Step::shown(Kind::Empty, true), [Step::Name, Step::Kind, Step::Options, Step::Package, Step::Summary]);
    assert_eq!(Step::Options.next(Kind::Empty, true), Some(Step::Package));
    assert_eq!(Step::Summary.back(Kind::Empty, true), Some(Step::Package));
    assert_eq!(Step::Options.next(Kind::Empty, false), Some(Step::Summary));
}

#[test]
fn names_are_checked_against_the_rules_and_the_game() {
    let s = game_folder();
    let game = game_path(&s);
    s.write("game/update/x64/dlcpacks/mpbeach/dlc.rpf", b"");
    s.write("game/mods/update/x64/dlcpacks/mine/dlc.rpf", b"");
    assert_eq!(name_problem("", Some(&game)), Some(NameProblem::Empty));
    assert_eq!(name_problem("My_Pack", Some(&game)), Some(NameProblem::Invalid));
    assert_eq!(name_problem("1pack", None), Some(NameProblem::Invalid));
    assert_eq!(name_problem(&"a".repeat(33), None), Some(NameProblem::Invalid));
    assert_eq!(name_problem("mpbeach", Some(&game)), Some(NameProblem::Taken));
    assert_eq!(name_problem("mine", Some(&game)), Some(NameProblem::Taken));
    assert_eq!(name_problem("mpbeach", None), None);
    assert_eq!(name_problem("my_cars2", Some(&game)), None);
}

#[test]
fn next_waits_for_a_valid_name() {
    let s = game_folder();
    let game = game_path(&s);
    let mut w = Wizard::new(Some(game.clone()));
    assert!(!w.can_next() && !w.next());
    w.set_name("Bad Name");
    assert!(!w.can_next());
    w.set_name("good");
    assert!(w.next());
    assert_eq!(w.step, Step::Kind);
}

#[test]
fn the_content_step_needs_a_finished_plan() {
    let s = game_folder();
    let mut w = named(&game_path(&s), "cars");
    w.next();
    w.set_kind(Kind::Vehicles);
    assert!(w.next());
    assert_eq!(w.step, Step::Content);
    assert!(!w.can_next(), "no folder yet");
    assert!(w.start_plan().is_none(), "nothing to plan without a folder");
    w.set_source(PathBuf::from("/src"));
    let (id, spec) = w.start_plan().expect("a plan starts");
    assert_eq!(spec.source.as_deref(), Some(Path::new("/src")));
    assert!(w.start_plan().is_none(), "already planning");
    assert!(!w.can_next());
    w.plan_done(id, Err("no files".into()));
    assert_eq!(w.plan, PlanState::Failed("no files".into()));
    assert!(!w.can_next());
    // Another folder: the result of the first plan no longer counts.
    w.set_source(PathBuf::from("/src2"));
    let (second, _) = w.start_plan().expect("planned again");
    w.plan_done(id, Ok(Plan::default()));
    assert_eq!(w.plan, PlanState::Planning);
    w.plan_done(second, Ok(Plan::default()));
    assert!(w.can_next());
}

#[test]
fn a_new_name_or_kind_plans_again() {
    let s = game_folder();
    let mut w = named(&game_path(&s), "cars");
    w.set_kind(Kind::Vehicles);
    w.set_source(PathBuf::from("/src"));
    w.plan = ready_plan();
    w.set_name("cars");
    assert_eq!(w.plan, ready_plan(), "the same name keeps the plan");
    w.set_name("cars2");
    assert_eq!(w.plan, PlanState::None);
    w.plan = ready_plan();
    w.set_kind(Kind::Stream);
    assert_eq!(w.plan, PlanState::None);
    assert!(w.start_plan().is_some());
}

#[test]
fn the_destination_defaults_to_the_open_gta_v_game() {
    let s = game_folder();
    let game = game_path(&s);
    let mut w = named(&game, "cars");
    assert_eq!(w.destination(), Some(Destination::Game));
    assert_eq!(w.target(), Some(game.join("mods/update/x64/dlcpacks/cars/dlc.rpf")));
    assert_eq!(w.list_state(), ListState::Added);
    w.add_to_list = false;
    assert_eq!(w.list_state(), ListState::Off);
    assert!(!w.spec().add_to_list);
    w.choose_folder(PathBuf::from("/out"));
    assert_eq!(w.destination(), Some(Destination::Folder(PathBuf::from("/out"))));
    assert_eq!(w.target(), Some(PathBuf::from("/out/cars/dlc.rpf")));
    assert_eq!(w.list_state(), ListState::Outside);
    w.choose_game();
    assert_eq!(w.destination(), Some(Destination::Game));
}

#[test]
fn clicking_the_folder_card_chooses_it_before_a_folder_is_picked() {
    let s = game_folder();
    let mut w = named(&game_path(&s), "cars");
    w.step = Step::Options;
    assert_eq!(view(&w).place, Place::Game as i32);
    w.choose_folder_place();
    let v = view(&w);
    assert_eq!((v.place, v.folder.as_str()), (Place::Folder as i32, ""), "chosen without a folder");
    assert!(!v.can_next, "Next waits for the folder");
    assert_eq!(w.list_state(), ListState::Outside);
    w.choose_package();
    assert_eq!(view(&w).place, Place::Package as i32);
    w.choose_folder_place();
    w.choose_folder(PathBuf::from("/out"));
    let v = view(&w);
    assert_eq!((v.place, v.folder.as_str()), (Place::Folder as i32, "/out"));
    assert!(v.can_next);
    w.choose_game();
    assert_eq!(view(&w).place, Place::Game as i32, "the first card can be chosen again");
    assert!(w.folder.is_some(), "the folder is kept for later");
}

#[test]
fn the_place_cards_choose_at_once() {
    let s = game_folder();
    let game = game_path(&s);
    install_app(Some(&game));
    let ui = headless();
    open(&ui);
    name_edited("cars");
    action(&ui, "next", 0);
    action(&ui, "next", 0);
    assert_eq!(shown().step, Step::Options as i32);
    action(&ui, "place", 1);
    assert_eq!(shown().place, Place::Folder as i32);
    assert!(!shown().can_next);
    action(&ui, "place", 2);
    assert_eq!(shown().place, Place::Package as i32);
    assert!(shown().can_next);
    action(&ui, "place", 0);
    assert_eq!(shown().place, Place::Game as i32);
}

#[test]
fn the_wizard_opens_in_a_window_of_its_own() {
    let s = game_folder();
    install_app(Some(&game_path(&s)));
    let ui = headless();
    assert!(!is_open());
    open(&ui);
    let win = window().expect("the wizard's window");
    assert!(is_open() && win.window().is_visible());
    win.set_name("my_pack".into());
    name_edited("my_pack");
    win.set_order(12);
    // Closing the window cancels; opening it again starts afresh.
    win.window().dispatch_event(slint::platform::WindowEvent::CloseRequested);
    assert!(!is_open());
    assert!(with_wizard(|_| ()).is_none());
    open(&ui);
    assert!(is_open());
    assert_eq!((win.get_name().as_str(), win.get_order()), ("", DEFAULT_ORDER as i32));
    assert_eq!(shown().step, Step::Name as i32);
    with_wizard(|w| w.running = true);
    win.window().dispatch_event(slint::platform::WindowEvent::CloseRequested);
    assert!(is_open(), "the window stays open while the pack is created");
}

#[test]
fn without_gta_v_the_pack_can_only_go_into_a_folder() {
    let s = Scratch::new("dlc-rdr2");
    s.write("RDR2.exe", b"");
    for game in [None, Some(s.path().to_path_buf())] {
        let mut w = Wizard::new(game);
        assert!(w.game.is_none() && !w.to_game());
        w.set_name("cars");
        w.step = Step::Options;
        w.choose_game();
        assert!(!w.to_game());
        assert!(!w.can_next(), "no folder chosen");
        w.choose_folder(PathBuf::from("/out"));
        assert!(w.can_next());
    }
}

#[test]
fn the_view_follows_the_steps() {
    let s = game_folder();
    let mut w = named(&game_path(&s), "cars");
    let v = view(&w);
    assert_eq!((v.step, v.step_number, v.step_count), (0, 1, 4));
    assert!(v.can_next && !v.can_back && v.can_to_game);
    assert_eq!(v.place, Place::Game as i32);
    w.next();
    w.set_kind(Kind::Stream);
    w.next();
    w.set_source(PathBuf::from("/src"));
    w.plan = PlanState::Ready(Plan {
        files: vec![(PathBuf::from("/src/a.ydr"), "x64/levels/gta5/cars/cars.rpf/a.ydr".into())],
        warnings: vec!["one".into(), "two".into()],
        ..Plan::default()
    });
    let v = view(&w);
    assert_eq!((v.step, v.step_number, v.step_count, v.kind), (2, 3, 5, 2));
    assert_eq!(v.plan_count, 1);
    assert_eq!(v.plan_files.row_data(0).as_deref(), Some("x64/levels/gta5/cars/cars.rpf/a.ydr"));
    assert_eq!(v.plan_warnings, "one\ntwo");
    w.set_name("Bad");
    let v = view(&w);
    assert_eq!(v.name_problem, NameProblem::Invalid as i32);
}

#[test]
fn the_summary_is_reached_and_create_is_offered() {
    let s = game_folder();
    let mut w = named(&game_path(&s), "cars");
    while w.next() {}
    assert_eq!(w.step, Step::Summary);
    assert!(w.can_next());
    w.running = true;
    assert!(!w.can_next() && !w.back());
}

#[test]
fn the_status_says_what_was_created() {
    let created = CreatedPack {
        path: PathBuf::from("/g/mods/update/x64/dlcpacks/cars/dlc.rpf"),
        listed: true,
        files: 3,
        bytes: 2048,
        warnings: Vec::new(),
    };
    let msg = created_message("cars", &created, &Destination::Game, true);
    assert!(msg.starts_with("Created DLC pack cars: /g/mods/update/x64/dlcpacks/cars/dlc.rpf (3 file(s)"), "{msg}");
    assert!(msg.ends_with("; added to dlclist.xml"), "{msg}");
    let unlisted = CreatedPack { listed: false, warnings: vec!["x is left out".into()], ..created };
    assert!(created_message("cars", &unlisted, &Destination::Game, true).contains("already lists it"));
    let msg = created_message("cars", &unlisted, &Destination::Game, false);
    assert!(msg.contains("not added to dlclist.xml"), "{msg}");
    assert!(msg.ends_with("1 warning(s): x is left out"), "{msg}");
    let folder = Destination::Folder(PathBuf::from("/out"));
    assert!(created_message("cars", &unlisted, &folder, false).contains("outside the game folder"));
    let package = Destination::Package { path: PathBuf::from("/out/cars.oiv"), info: Default::default() };
    let listed = CreatedPack { listed: true, path: PathBuf::from("/out/cars.oiv"), ..unlisted };
    let msg = created_message("cars", &listed, &package, true);
    assert!(msg.starts_with("Created OpenIV package /out/cars.oiv with DLC pack cars"), "{msg}");
    assert!(msg.contains("installing it adds the pack to dlclist.xml"), "{msg}");
}

#[test]
fn the_wizard_opens_and_walks_through_an_empty_pack() {
    let s = game_folder();
    let game = game_path(&s);
    install_app(Some(&game));
    let ui = headless();
    open(&ui);
    assert!(is_open());
    assert_eq!(window().expect("the window").get_order(), DEFAULT_ORDER as i32);
    assert!(!shown().can_next);
    name_edited("my_pack");
    assert!(shown().can_next);
    action(&ui, "next", 0);
    action(&ui, "kind", 0);
    action(&ui, "next", 0);
    assert_eq!(shown().step, Step::Options as i32);
    action(&ui, "list", 0);
    action(&ui, "order", 45);
    action(&ui, "next", 0);
    let v = shown();
    assert_eq!(v.step, Step::Summary as i32);
    assert_eq!(v.list_state, ListState::Off as i32);
    assert!(v.target.ends_with("dlc.rpf"));
    let spec = with_wizard(|w| w.spec()).expect("open");
    assert_eq!((spec.order, spec.add_to_list), (45, false));
    action(&ui, "back", 0);
    assert_eq!(shown().step, Step::Options as i32);
    action(&ui, "cancel", 0);
    assert!(!is_open());
    assert!(with_wizard(|_| ()).is_none());
}

#[test]
fn a_created_pack_in_the_game_is_shown_and_can_be_undone() {
    let s = game_folder();
    let game = game_path(&s);
    install_app(Some(&game));
    let ui = headless();
    open_listing(&game, "");
    open(&ui);
    let mut spec = Spec::new("my_pack", Kind::Empty);
    spec.add_to_list = false;
    let result = dlc_pack::create(Some(&game), None, &spec, &Destination::Game);
    finish(&ui, &spec, &Destination::Game, result);
    assert!(game.join("mods/update/x64/dlcpacks/my_pack/dlc.rpf").is_file());
    assert!(!is_open());
    assert_eq!(
        with_app(|a| a.listing.as_ref().map(|l| l.vpath.to_ascii_lowercase())).as_deref(),
        Some("update/x64/dlcpacks/my_pack")
    );
    assert_eq!(with_app(|a| a.selected), Some(index_of("dlc.rpf")));
    assert!(ui.get_can_undo());
    let status = ui.get_status().to_string();
    assert!(status.starts_with("Created DLC pack my_pack") && status.contains("not added"), "{status}");
}

#[test]
fn a_failure_stays_in_the_wizard() {
    let s = game_folder();
    let game = game_path(&s);
    install_app(Some(&game));
    let ui = headless();
    open(&ui);
    with_wizard(|w| w.running = true);
    let spec = Spec::new("my_pack", Kind::Empty);
    finish(&ui, &spec, &Destination::Game, Err(anyhow::anyhow!("disk full")));
    assert!(is_open());
    let v = shown();
    assert!(!v.running);
    assert_eq!(v.error, "Creating the pack failed: disk full");
}

#[test]
fn a_taken_name_only_blocks_the_game() {
    let s = game_folder();
    let game = game_path(&s);
    s.write("game/update/x64/dlcpacks/mpbeach/dlc.rpf", b"");
    let mut w = named(&game, "mpbeach");
    assert_eq!(w.name_problem, Some(NameProblem::Taken));
    assert!(w.next(), "the name step only warns");
    assert!(w.next());
    assert_eq!(w.step, Step::Options);
    assert_eq!(w.place, Place::Game);
    assert!(!w.can_next(), "the game has a pack of that name");
    w.choose_folder(PathBuf::from("/out"));
    assert!(w.can_next());
    w.choose_package();
    assert!(w.can_next());
    w.choose_game();
    w.step = Step::Summary;
    assert!(!w.can_next());
}

#[test]
fn a_package_takes_its_details_and_lists_the_pack_when_installed() {
    let s = game_folder();
    let mut w = named(&game_path(&s), "cars");
    w.next();
    w.next();
    w.choose_package();
    assert_eq!(w.destination(), None, "the path is asked for when creating");
    assert!(w.next());
    assert_eq!(w.step, Step::Package);
    assert_eq!(w.details.info.name, "cars", "named after the pack");
    w.details.info.author.clear();
    assert!(!w.can_next(), "no author yet");
    w.edit_details("author", "Me");
    w.edit_details("version", "1.2 Beta");
    assert!(w.can_next());
    w.edit_details("name", "My cars");
    w.set_name("cars");
    assert_eq!(w.details.info.name, "My cars", "an edited package name stays");
    assert!(w.next());
    assert_eq!(w.step, Step::Summary);
    assert_eq!(w.list_state(), ListState::PackageAdds);
    assert!(w.spec().add_to_list);
    w.add_to_list = false;
    assert_eq!(w.list_state(), ListState::PackageOff);
    assert!(!w.spec().add_to_list);
    let dest = w.package_destination(PathBuf::from("/out/cars.oiv"));
    let Destination::Package { path, info } = &dest else { panic!("a package") };
    assert_eq!(
        (path.as_path(), info.name.as_str(), info.version.as_str()),
        (Path::new("/out/cars.oiv"), "My cars", "1.2 Beta")
    );
    let v = view(&w);
    assert_eq!((v.place, v.step, v.step_count), (Place::Package as i32, Step::Summary as i32, 5));
    assert_eq!(v.details.author, "Me");
}

#[test]
fn a_pack_saved_as_a_package_installs_into_the_game() {
    let s = game_folder();
    let game = game_path(&s);
    install_app(Some(&game));
    let ui = headless();
    open(&ui);
    name_edited("my_pack");
    action(&ui, "next", 0);
    action(&ui, "next", 0);
    action(&ui, "place", 2);
    action(&ui, "next", 0);
    assert_eq!(shown().step, Step::Package as i32);
    details_edited("author", "Tester");
    action(&ui, "next", 0);
    let v = shown();
    assert_eq!(v.step, Step::Summary as i32);
    assert!(v.can_next);
    let oiv = s.path().join("my_pack.oiv");
    let (spec, dest) = with_wizard(|w| (w.spec(), w.package_destination(oiv.clone()))).expect("open");
    let result = dlc_pack::create(Some(&game), None, &spec, &dest);
    finish(&ui, &spec, &dest, result);
    assert!(!is_open());
    let status = ui.get_status().to_string();
    assert!(status.starts_with("Created OpenIV package") && status.contains("adds the pack"), "{status}");
    let package = openrage_app::oiv::Package::open(&oiv).expect("a package");
    assert_eq!((package.metadata.name.as_str(), package.metadata.author.as_str()), ("my_pack", "Tester"));
    assert!(!game.join("mods/update/x64/dlcpacks/my_pack").exists(), "nothing goes into the game");
}

#[test]
fn creating_waits_for_a_running_task_and_can_be_tried_again() {
    let s = game_folder();
    install_app(Some(&game_path(&s)));
    let ui = headless();
    open(&ui);
    name_edited("my_pack");
    for (what, value) in [("next", 0), ("kind", 0), ("next", 0), ("next", 0)] {
        action(&ui, what, value);
    }
    assert_eq!(shown().step, Step::Summary as i32);
    let out = s.path().join("out");
    set_busy(&ui, true, "Installing…".into());
    start_create(&ui, Destination::Folder(out.clone()));
    assert_eq!(ui.get_status(), mods_ui::WAIT_FOR_TASK);
    let state = with_wizard(|w| (w.running, w.error.clone())).expect("open");
    assert_eq!(state, (false, mods_ui::WAIT_FOR_TASK.to_owned()));
    assert!(shown().can_next, "the button stays usable");
    assert!(!out.exists());
}
