//! `bookself` — the desktop window.
//!
//! Needs the `gui` feature, because egui is a big dependency and the engine tests
//! should not have to build it:
//!
//! ```text
//! cargo run -p bookself-app --features gui --bin bookself
//! ```

fn main() {
    if let Err(error) = bookself_app::gui::run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
