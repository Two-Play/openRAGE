//! UI test with Slint's testing backend (no display needed): the keys of the particle editor.

use std::cell::Cell;
use std::rc::Rc;

use openrage_ui::ParticleWindow;
use slint::ComponentHandle;
use slint::platform::{Key, WindowEvent};

#[test]
fn ctrl_s_saves_only_changes_that_may_be_saved() {
    i_slint_backend_testing::init_no_event_loop();
    let win = ParticleWindow::new().expect("the window builds");
    let saves = Rc::new(Cell::new(0));
    let count = Rc::clone(&saves);
    win.on_save(move || count.set(count.get() + 1));
    win.show().expect("the window shows");

    let ctrl_s = || {
        let window = win.window();
        window.dispatch_event(WindowEvent::KeyPressed { text: Key::Control.into() });
        window.dispatch_event(WindowEvent::KeyPressed { text: "s".into() });
        window.dispatch_event(WindowEvent::KeyReleased { text: "s".into() });
        window.dispatch_event(WindowEvent::KeyReleased { text: Key::Control.into() });
    };
    for (editable, modified, expected) in [(false, true, 0), (true, false, 0), (true, true, 1)] {
        win.set_editable(editable);
        win.set_modified(modified);
        ctrl_s();
        assert_eq!(saves.get(), expected, "editable {editable}, modified {modified}");
    }
}
