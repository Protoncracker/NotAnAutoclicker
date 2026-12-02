//! Windows entry point. All logic lives in the library crate (see `lib.rs`); this binary only
//! opens the control window and surfaces a startup failure.
//!
//! The release build uses the Windows GUI subsystem, so there is no console attached: a
//! startup error must reach the user through a native message box, never only through stderr
//! where nobody would see it.

#![windows_subsystem = "windows"]

fn main() {
    #[cfg(windows)]
    {
        if let Err(error) = notanautoclicker::ui::run() {
            notanautoclicker::ui::report_fatal(&error);
        }
    }
}
