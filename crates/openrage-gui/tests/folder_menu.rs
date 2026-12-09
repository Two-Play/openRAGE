//! UI test with Slint's testing backend (no display needed): a right click on the empty part of the file list
//! drops the selection and opens the folder's own menu; a right click on a row keeps the row's menu.

use std::cell::RefCell;
use std::rc::Rc;

use openrage_ui::{AppWindow, FileRow, ListLine, TileLine};

use i_slint_backend_testing::ElementHandle;
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, ModelRc, VecModel};

/// The main window with one file in the list, shown in `view_mode`, and the folder actions it asks for.
fn window(view_mode: i32) -> (AppWindow, Rc<RefCell<Vec<String>>>) {
    thread_local! {
        static BACKEND_SET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    if !BACKEND_SET.replace(true) {
        i_slint_backend_testing::init_no_event_loop();
    }
    let ui = AppWindow::new().expect("the main window builds");
    slint::select_bundled_translation("en").expect("English source language");
    ui.window().set_size(slint::LogicalSize::new(1400.0, 900.0));
    ui.set_view_mode(view_mode);
    ui.set_files(ModelRc::new(VecModel::from(vec![FileRow { name: "a.txt".into(), ..Default::default() }])));
    ui.set_list_lines(ModelRc::new(VecModel::from(vec![ListLine { header: -1, row: 0 }])));
    ui.set_tile_lines(ModelRc::new(VecModel::from(vec![TileLine {
        header: -1,
        start: 0,
        count: 1,
        headers_before: 0,
    }])));
    ui.set_file_selected(0);
    let actions = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&actions);
    ui.on_folder_action(move |a| seen.borrow_mut().push(a.to_string()));
    ui.show().expect("the window shows");
    (ui, actions)
}

fn right_click(ui: &AppWindow, position: LogicalPosition) {
    let window = ui.window();
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed { position, button: PointerEventButton::Right });
    window.dispatch_event(WindowEvent::PointerReleased { position, button: PointerEventButton::Right });
}

/// A point inside the element, `dx`/`dy` from its top-left corner.
fn inside(e: &ElementHandle, dx: f32, dy: f32) -> LogicalPosition {
    let pos = e.absolute_position();
    LogicalPosition::new(pos.x + dx, pos.y + dy)
}

fn list_box(ui: &AppWindow) -> ElementHandle {
    ElementHandle::find_by_element_id(ui, "AppWindow::list-box").next().expect("the file list")
}

/// The row of a.txt in the list view, or its tile in the icon view (both exist; one is hidden).
fn row(ui: &AppWindow, view_mode: i32) -> ElementHandle {
    ElementHandle::find_by_element_type_name(ui, "FileItem")
        .find(|e| {
            let width = e.size().width;
            e.accessible_label().is_some_and(|l| l.starts_with("a.txt"))
                && if view_mode == 0 { width > 400.0 } else { width > 0.0 && width < 400.0 }
        })
        .expect("the row of a.txt")
}

#[test]
fn the_empty_part_of_the_list_has_the_folder_menu_in_both_views() {
    for view_mode in [0, 1] {
        let (ui, actions) = window(view_mode);
        let list = list_box(&ui);
        // Well below the only row or tile.
        right_click(&ui, inside(&list, list.size().width / 2.0, list.size().height - 20.0));
        assert_eq!(*actions.borrow(), ["deselect"], "view {view_mode}");
    }
}

#[test]
fn a_row_keeps_its_own_menu() {
    for view_mode in [0, 1] {
        let (ui, actions) = window(view_mode);
        let row = row(&ui, view_mode);
        right_click(&ui, inside(&row, row.size().width / 2.0, row.size().height / 2.0));
        assert!(actions.borrow().is_empty(), "view {view_mode}: {:?}", actions.borrow());
    }
}
