//! `bookself` — the desktop window.
//!
//! Needs the `gui` feature, because egui is a big dependency and the engine tests
//! should not have to build it:
//!
//! ```text
//! cargo run -p bookself-app --features gui --bin bookself
//! ```

// The window is a GUI, not a console program: without this, Windows links the binary
// as a console app and a blank black command window opens beside Bookself - and
// closing that window takes Bookself with it, because the console is attached to
// the same process. With it, the window opens alone; running from a terminal
// returns the prompt at once while the window stays open, which is fine, because
// the window says everything and `diagnostics` keeps its crash notes on disk.
// The preview binary (`main.rs`) prints a trial balance to a terminal on purpose,
// so it keeps its console.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    if let Err(error) = bookself_app::gui::run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
