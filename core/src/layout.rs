//! Where the old HUD was put with the game's `/hudlayout` editor: one line per block that is not
//! at rest, as `<block> = <x> <y> <scale> <hidden>`, with x and y as fractions of the screen.
//!
//! The injected script edits it and hands the text back through the heartbeat, and it is kept
//! next to the plugin so it survives the session.

use std::{io::ErrorKind, path::Path};

use crate::{
    log::{info, warning},
    util::{read_file, replace_file},
};

pub const FILE: &str = "gtaw-oldhud.layout.txt";
const MAX_BYTES: u64 = 4096;

const BLOCKS: [&str; 7] = [
    "cash", "bank", "staff", "els", "location", "vehicle", "footer",
];

/// True for text in exactly that shape. Every layout the page hands back and every one read off
/// the disk goes through this, so neither can carry anything but short numeric lines.
pub fn is_valid(text: &str) -> bool {
    text.len() as u64 <= MAX_BYTES
        && text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .all(|line| is_block(line).unwrap_or(false))
}

fn is_block(line: &str) -> Option<bool> {
    let (block, values) = line.split_once('=')?;
    let mut values = values.split_ascii_whitespace();
    let ok = BLOCKS.contains(&block.trim())
        && is_number(values.next()?, -1.0, 1.0)
        && is_number(values.next()?, -1.0, 1.0)
        && is_number(values.next()?, 0.25, 4.0)
        && matches!(values.next()?, "0" | "1");
    Some(ok && values.next().is_none())
}

/// A plain decimal, which is what the script writes. No exponents, no signs but one minus.
fn is_number(text: &str, low: f64, high: f64) -> bool {
    text.len() <= 12
        && text
            .strip_prefix('-')
            .unwrap_or(text)
            .bytes()
            .all(|b| b.is_ascii_digit() || b == b'.')
        && text.parse::<f64>().is_ok_and(|n| n >= low && n <= high)
}

/// The saved layout, or nothing when there is none or it does not validate.
pub fn load(dir: &Path) -> String {
    let text = match read_file(&dir.join(FILE), MAX_BYTES) {
        Ok(bytes) => String::from_utf8(bytes).unwrap_or_else(|_| "?".into()),
        Err(e) if e.kind() == ErrorKind::NotFound => return String::new(),
        Err(_) => "?".into(),
    };
    if is_valid(&text) {
        text.replace('\r', "")
    } else {
        warning!("{FILE} is not a layout this plugin wrote; ignoring it");
        String::new()
    }
}

/// Keeps a layout. An empty one is what a Reset in the editor leaves, and is kept too.
pub fn save(dir: &Path, text: &str) {
    if !is_valid(text) {
        warning!("The page handed back a layout that does not validate; not written");
        return;
    }
    let mut out = String::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        out.push_str(line);
        out.push_str("\r\n");
    }
    match replace_file(&dir.join(FILE), out.as_bytes()) {
        Ok(()) => info!("Layout saved to {FILE}"),
        Err(e) => warning!("Could not write {FILE}: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_scripts_own_shape_is_valid() {
        for good in [
            "",
            "\r\n\r\n",
            "cash = 0.01000 -0.02000 1.00 0",
            "footer = -1 1 0.6 1\nvehicle=0 0 3.00 0\r\n",
        ] {
            assert!(is_valid(good), "refused {good:?}");
        }
        for bad in [
            "cash",
            "cash =",
            "cash = 0 0 1",
            "cash = 0 0 1 2",
            "cash = 0 0 1 0 0",
            "cash = 1.5 0 1 0",
            "cash = 0 0 9 0",
            "cash = 1e-1 0 1 0",
            "cash = nan 0 1 0",
            "cash = --1 0 1 0",
            "cash = +1 0 1 0",
            "cash = . 0 1 0",
            "cash = 0.00000000001 0 1 0",
            "wallet = 0 0 1 0",
            "cash = 0 0 1 0; x",
        ] {
            assert!(!is_valid(bad), "accepted {bad:?}");
        }
        assert!(!is_valid(&"cash = 0 0 1 0\n".repeat(400)));
    }

    #[test]
    fn it_survives_a_round_trip_and_ignores_a_file_it_did_not_write() {
        let dir = std::env::temp_dir().join(format!("oldhud-layout-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(load(&dir), "");
        save(&dir, "cash = 0.1 0.2 1.05 0\nels = 0 0 1 1");
        assert_eq!(load(&dir), "cash = 0.1 0.2 1.05 0\nels = 0 0 1 1\n");
        save(&dir, "<script>");
        assert_eq!(load(&dir), "cash = 0.1 0.2 1.05 0\nels = 0 0 1 1\n");
        save(&dir, "");
        assert_eq!(load(&dir), "");
        std::fs::write(dir.join(FILE), "not ours").unwrap();
        assert_eq!(load(&dir), "");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
