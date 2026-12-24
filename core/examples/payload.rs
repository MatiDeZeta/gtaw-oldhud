//! Prints the exact expression the plugin installs, for reading it or trying it in a browser.
//! An argument names a folder to take the settings, layout and font from.

use oldhud_core::{layout, payload::Payload, settings::Settings};
use std::path::PathBuf;

fn main() {
    let dir = std::env::args_os().nth(1).map(PathBuf::from);
    let (settings, dir) = match dir {
        Some(dir) => (Settings::load(&dir), dir),
        None => (Settings::defaults(), PathBuf::new()),
    };
    let layout = if dir.as_os_str().is_empty() {
        String::new()
    } else {
        layout::load(&dir)
    };
    println!("{}", Payload::new(&settings, &dir).install(&layout));
}
