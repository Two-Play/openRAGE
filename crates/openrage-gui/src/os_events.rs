//! Events the main window gets straight from the system (winit), beside Slint's own: files dropped from other
//! applications, and the back and forward buttons of a mouse. Winit gives a window one such filter, so both share it.
//! Does nothing on other backends (the testing backend).

use slint::winit_030::winit::event::{ElementState, MouseButton, WindowEvent};
use slint::winit_030::{EventResult, WinitWindowAccessor};

use crate::*;

/// A step through the history of the main window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Back,
    Forward,
}

/// The step of a mouse button: its side buttons go back and forward, the others do not.
pub(crate) fn step_of(button: MouseButton) -> Option<Step> {
    match button {
        MouseButton::Back => Some(Step::Back),
        MouseButton::Forward => Some(Step::Forward),
        _ => None,
    }
}

/// Goes back or forward, as the toolbar's arrows and Alt+Left / Alt+Right do.
pub(crate) fn go(ui: &AppWindow, step: Step) {
    match step {
        Step::Back => ui.invoke_go_back(),
        Step::Forward => ui.invoke_go_forward(),
    }
}

pub(crate) fn watch(ui: &AppWindow) {
    let drops = drop_ui::OsDrops::new(ui);
    let weak = ui.as_weak();
    ui.window().on_winit_window_event(move |_, event| {
        match event {
            WindowEvent::DroppedFile(path) => drops.push(path.clone()),
            WindowEvent::MouseInput { state, button, .. } => {
                if let Some(step) = step_of(*button) {
                    if *state == ElementState::Pressed {
                        with_ui(&weak, |ui| go(ui, step));
                    }
                    // Not a click for the list or a view under the pointer.
                    return EventResult::PreventDefault;
                }
            }
            _ => {}
        }
        EventResult::Propagate
    });
}

#[cfg(test)]
mod tests;
