//! The windows of the OpenRAGE graphical explorer, written in Slint (`ui/`).
//!
//! `ui/app.slint` re-exports every window and every type the explorer fills in;
//! each window lives in `ui/windows/`, what more windows share in
//! `ui/widgets.slint` and `ui/types.slint`, colours and sizes in `ui/theme.slint`.

slint::include_modules!();
