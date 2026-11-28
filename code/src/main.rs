#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod dialogs;
mod selftest;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(|s| s.as_str()) == Some("--selftest") {
        if let Some(path) = args.get(2) {
            selftest::run(std::path::Path::new(path));
        }
        return;
    }
    if let Err(e) = app::run() {
        dialogs::alert(
            "VeilVault",
            &format!("VeilVault could not open its window.\n\nIt needs a graphics driver with OpenGL 2.0 or newer. Update your graphics driver (or your system) and try again.\n\nDetails: {e}"),
        );
    }
}
