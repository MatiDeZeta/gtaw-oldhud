//! One log file next to the plugin. The plugin talks to a debugger endpoint and injects a script,
//! so a user who wants to know exactly what it did has to be able to read that back.

use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::Path,
    sync::Mutex,
};

/// Restarted past this size, keeping the previous one: a crash that happened before the current
/// launch is still readable.
const MAX_BYTES: u64 = 512 * 1024;

struct Log {
    file: File,
    clock: fn() -> String,
}

static LOG: Mutex<Option<Log>> = Mutex::new(None);

/// Opens the log. Until this is called, and if it fails, writing to it does nothing.
pub fn open(dir: &Path, clock: fn() -> String) {
    let path = dir.join("gtaw-oldhud.log");
    if fs::metadata(&path).is_ok_and(|m| m.len() >= MAX_BYTES) {
        let _ = fs::rename(&path, dir.join("gtaw-oldhud.log.prev"));
    }
    if let Ok(file) = OpenOptions::new().create(true).append(true).open(&path) {
        *LOG.lock().unwrap_or_else(|e| e.into_inner()) = Some(Log { file, clock });
    }
    write("INFO", "----- gtaw-oldhud starting -----");
}

pub fn write(level: &str, message: &str) {
    if let Some(log) = LOG.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        // One line per message, whatever the message carried. Some of it comes off a socket.
        let message: String = message
            .chars()
            .take(1000)
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let line = format!("[{}] {level:<5} {message}\n", (log.clock)());
        // One write per line and no buffer, so a crash cannot lose what was already logged.
        let _ = log.file.write_all(line.as_bytes());
    }
}

macro_rules! info { ($($arg:tt)*) => { $crate::log::write("INFO", &format!($($arg)*)) } }
macro_rules! warning { ($($arg:tt)*) => { $crate::log::write("WARN", &format!($($arg)*)) } }
pub(crate) use {info, warning};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_writes_one_line_per_message_and_rolls_over() {
        let dir = std::env::temp_dir().join(format!("oldhud-log-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("gtaw-oldhud.log");
        fs::write(&path, vec![b'x'; MAX_BYTES as usize]).unwrap();

        open(&dir, || "2026-12-24 12:00:00".into());
        info!("caf\u{e9} {}", 1);
        warning!("two\r\nlines");

        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "[2026-12-24 12:00:00] INFO  ----- gtaw-oldhud starting -----\n\
             [2026-12-24 12:00:00] INFO  caf\u{e9} 1\n\
             [2026-12-24 12:00:00] WARN  two  lines\n"
        );
        assert!(dir.join("gtaw-oldhud.log.prev").exists());
        *LOG.lock().unwrap() = None;
        fs::remove_dir_all(&dir).unwrap();
    }
}
