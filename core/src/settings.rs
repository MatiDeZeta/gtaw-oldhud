//! One plain text file next to the plugin, written on first run with every option listed,
//! explained and set to its default.
//!
//! There are no size or position settings beyond one scale and one pair of nudges. The old HUD's
//! geometry is what makes it the old HUD, so it lives in the injected script.

use std::{
    fs::OpenOptions,
    io::{ErrorKind, Write},
    path::Path,
};

use crate::{
    log::{info, warning},
    util::read_file,
};

pub const FILE: &str = "gtaw-oldhud.settings.txt";
const MAX_BYTES: u64 = 256 * 1024;

/// What is written on first run. It is also where the defaults come from, so what the file says
/// and what the plugin does cannot drift apart.
pub const DEFAULT_TEXT: &str = include_str!("hud/settings.txt");

/// Which of the old HUD's versions to draw. They are the two there are screenshots of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Style {
    V2_0,
    #[default]
    V3_8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Units {
    #[default]
    Imperial,
    Metric,
    /// Whatever the in-game speedometer is set to.
    Auto,
}

/// A colour that is known to be `#rgb` or `#rrggbb`. These are pasted into a stylesheet, so
/// anything else is refused rather than escaped.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Color(String);

impl Color {
    pub fn parse(text: &str) -> Option<Self> {
        let digits = text.strip_prefix('#')?;
        let hex = digits.bytes().all(|b| b.is_ascii_hexdigit());
        (hex && matches!(digits.len(), 3 | 6)).then(|| Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Settings {
    pub off: bool,
    pub port: u16,
    pub style: Style,

    pub show_cash: bool,
    pub show_bank: bool,
    pub show_location: bool,
    pub show_speed: bool,
    pub show_fuel: bool,
    pub show_odometer: bool,
    pub show_aviation: bool,
    pub show_staff: bool,
    pub show_els: bool,
    pub els_hold_ms: u32,
    pub show_footer: bool,
    pub show_players: bool,
    pub show_time: bool,

    /// Which of the current HUD's widgets to make transparent, by the names in the file.
    pub hide_new: Vec<String>,

    pub server_name: String,
    pub gamemode_name: String,
    pub max_players: u32,
    pub fuel_label: String,

    pub font_file: String,
    pub units: Units,
    pub font_scale: f64,
    pub font_weight: u32,
    pub dock_x: f64,
    pub dock_y: f64,

    pub text_color: Color,
    pub cash_color: Color,
    pub bank_color: Color,
    pub blue_color: Color,
    pub yellow_color: Color,
    pub red_color: Color,
    pub orange_color: Color,
    pub green_color: Color,
    pub admin_color: Color,
    pub tester_color: Color,
    pub outline_color: Color,
    pub outline_width: f64,
    pub text_alpha: f64,

    pub reconnect_ms: u32,
    pub heartbeat_ms: u32,
}

/// Why a value was not taken.
#[derive(Debug, PartialEq)]
enum Refused {
    UnknownKey,
    BadValue(&'static str),
}

impl Settings {
    /// The defaults, read out of the default file.
    pub fn defaults() -> Self {
        let mut settings = Self::default();
        let refused = settings.apply(DEFAULT_TEXT);
        debug_assert!(refused.is_empty(), "{refused:?}");
        settings
    }

    /// Reads the file next to the plugin, writing it first if there is none.
    pub fn load(dir: &Path) -> Self {
        let path = dir.join(FILE);
        let mut settings = Self::defaults();
        match read_file(&path, MAX_BYTES) {
            Ok(bytes) => {
                for problem in settings.apply(&String::from_utf8_lossy(&bytes)) {
                    warning!("{problem}");
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {
                let text = DEFAULT_TEXT.replace('\n', "\r\n");
                let written = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&path)
                    .and_then(|mut file| file.write_all(text.as_bytes()));
                match written {
                    Ok(()) => info!("Wrote the default settings to {FILE}"),
                    Err(e) => warning!("Could not write {FILE}: {e}"),
                }
            }
            Err(e) => warning!("Could not read {FILE}, using the defaults: {e}"),
        }
        settings
    }

    /// Applies a file's text. A line that is not understood keeps what was there before and is
    /// described in the result.
    pub fn apply(&mut self, text: &str) -> Vec<String> {
        let mut problems = Vec::new();
        for line in text.trim_start_matches('\u{feff}').lines() {
            let line = line.trim();
            if line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let (key, value) = (key.trim().to_ascii_lowercase(), value.trim());
            match self.set(&key, value) {
                Ok(()) => {}
                Err(Refused::UnknownKey) => problems.push(format!("Unknown setting '{key}'")),
                Err(Refused::BadValue(wanted)) => problems.push(format!(
                    "{key}: '{value}' is not {wanted}; keeping the default"
                )),
            }
        }
        problems
    }

    fn set(&mut self, key: &str, value: &str) -> Result<(), Refused> {
        match key {
            "off" => flag(&mut self.off, value),
            "port" => number(&mut self.port, value, 1, u16::MAX),
            "hud_style" => choice(
                &mut self.style,
                value,
                &[("2.0", Style::V2_0), ("3.8", Style::V3_8)],
                "2.0 or 3.8",
            ),

            "show_cash" => flag(&mut self.show_cash, value),
            "show_bank" => flag(&mut self.show_bank, value),
            "show_location" => flag(&mut self.show_location, value),
            "show_speed" => flag(&mut self.show_speed, value),
            "show_fuel" => flag(&mut self.show_fuel, value),
            "show_odometer" => flag(&mut self.show_odometer, value),
            "show_aviation" => flag(&mut self.show_aviation, value),
            "show_staff" => flag(&mut self.show_staff, value),
            "show_els" => flag(&mut self.show_els, value),
            "els_hold_ms" => number(&mut self.els_hold_ms, value, 0, 600_000),
            "show_footer" => flag(&mut self.show_footer, value),
            "show_players" => flag(&mut self.show_players, value),
            "show_time" => flag(&mut self.show_time, value),

            "hide_new" => {
                self.hide_new = value
                    .split(',')
                    .map(|part| part.trim().to_ascii_lowercase())
                    .collect();
                Ok(())
            }

            "server_name" => name(&mut self.server_name, value, 64),
            "gamemode_name" => name(&mut self.gamemode_name, value, 64),
            "max_players" => number(&mut self.max_players, value, 0, 100_000),
            "fuel_label" => name(&mut self.fuel_label, value, 32),

            // The settings file configures this plugin. It does not get to point it at some
            // other place on the disk and publish what it finds there.
            "font_file" if value.contains(['/', '\\', ':']) => {
                Err(Refused::BadValue("a plain file name"))
            }
            "font_file" => {
                self.font_file = printable(value, 120);
                Ok(())
            }
            "units" => choice(
                &mut self.units,
                value,
                &[
                    ("imperial", Units::Imperial),
                    ("metric", Units::Metric),
                    ("auto", Units::Auto),
                ],
                "imperial, metric or auto",
            ),
            "font_scale" => number(&mut self.font_scale, value, 0.2, 5.0),
            "font_weight" => number(&mut self.font_weight, value, 100, 900),
            "dock_x" => number(&mut self.dock_x, value, -1.0, 1.0),
            "dock_y" => number(&mut self.dock_y, value, -1.0, 1.0),

            "text_color" => color(&mut self.text_color, value),
            "cash_color" => color(&mut self.cash_color, value),
            "bank_color" => color(&mut self.bank_color, value),
            "blue_color" => color(&mut self.blue_color, value),
            "yellow_color" => color(&mut self.yellow_color, value),
            "red_color" => color(&mut self.red_color, value),
            "orange_color" => color(&mut self.orange_color, value),
            "green_color" => color(&mut self.green_color, value),
            "admin_color" => color(&mut self.admin_color, value),
            "tester_color" => color(&mut self.tester_color, value),
            "outline_color" => color(&mut self.outline_color, value),
            "outline_width" => number(&mut self.outline_width, value, 0.0, 8.0),
            "text_alpha" => number(&mut self.text_alpha, value, 0.05, 1.0),

            "reconnect_ms" => number(&mut self.reconnect_ms, value, 250, 120_000),
            "heartbeat_ms" => number(&mut self.heartbeat_ms, value, 500, 120_000),
            _ => Err(Refused::UnknownKey),
        }
    }
}

fn flag(target: &mut bool, value: &str) -> Result<(), Refused> {
    *target = match value.to_ascii_lowercase().as_str() {
        "1" | "yes" | "true" | "on" => true,
        "0" | "no" | "false" | "off" => false,
        _ => return Err(Refused::BadValue("yes or no")),
    };
    Ok(())
}

/// Not a number, infinity and anything outside the range all fail the same comparison.
fn number<T>(target: &mut T, value: &str, low: T, high: T) -> Result<(), Refused>
where
    T: std::str::FromStr + PartialOrd,
{
    match value.parse::<T>() {
        Ok(n) if n >= low && n <= high => {
            *target = n;
            Ok(())
        }
        _ => Err(Refused::BadValue("a number in range")),
    }
}

fn choice<T: Copy>(
    target: &mut T,
    value: &str,
    choices: &[(&str, T)],
    wanted: &'static str,
) -> Result<(), Refused> {
    let chosen = choices.iter().find(|(n, _)| value.eq_ignore_ascii_case(n));
    *target = chosen.ok_or(Refused::BadValue(wanted))?.1;
    Ok(())
}

fn color(target: &mut Color, value: &str) -> Result<(), Refused> {
    *target = Color::parse(value).ok_or(Refused::BadValue("a #rgb or #rrggbb colour"))?;
    Ok(())
}

/// Left empty, a name keeps its default.
fn name(target: &mut String, value: &str, max: usize) -> Result<(), Refused> {
    let value = printable(value, max);
    if !value.is_empty() {
        *target = value;
    }
    Ok(())
}

/// These reach the page as text, never as markup, so nothing in them can do harm there. Control
/// characters still have no business in a server name.
fn printable(value: &str, max: usize) -> String {
    let kept: String = value
        .chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect();
    kept.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(text: &str) -> (Settings, Vec<String>) {
        let mut settings = Settings::defaults();
        let problems = settings.apply(text);
        (settings, problems)
    }

    #[test]
    fn the_default_file_sets_everything_and_is_understood() {
        // Two different starting points end up the same, so the file leaves nothing unset.
        let mut other = Settings {
            port: 1,
            els_hold_ms: 1,
            max_players: 1,
            server_name: "x".into(),
            gamemode_name: "x".into(),
            fuel_label: "x".into(),
            font_file: "x".into(),
            hide_new: vec!["x".into()],
            style: Style::V2_0,
            units: Units::Auto,
            off: true,
            text_color: Color::parse("#123").unwrap(),
            reconnect_ms: 1,
            heartbeat_ms: 1,
            ..Settings::default()
        };
        assert_eq!(other.apply(DEFAULT_TEXT), Vec::<String>::new());
        assert_eq!(other, Settings::defaults());

        let d = Settings::defaults();
        assert_eq!((d.off, d.port, d.style), (false, 13172, Style::V3_8));
        assert!(d.show_cash && d.show_els && d.show_time);
        assert_eq!(d.server_name, "GTA.WORLD");
        assert_eq!(d.text_alpha, 0.784);
        assert_eq!(d.hide_new.len(), 10);
        assert!(DEFAULT_TEXT.is_ascii() && !DEFAULT_TEXT.contains('\r'));
    }

    #[test]
    fn values_are_read_the_way_people_type_them() {
        let (s, problems) = with(
            "\u{feff}off=ON\r\n  Port = 9000 \r\nunits=METRIC\nhud_style = 2.0\n\
             server_name = GTAW.ES = best \nhide_new = Cash , BANK\n# port = 1\nno equals\n",
        );
        assert_eq!(problems, Vec::<String>::new());
        assert!(s.off);
        assert_eq!(
            (s.port, s.units, s.style),
            (9000, Units::Metric, Style::V2_0)
        );
        assert_eq!(s.server_name, "GTAW.ES = best");
        assert_eq!(s.hide_new, ["cash", "bank"]);
    }

    #[test]
    fn a_bad_value_keeps_the_default_and_is_reported() {
        for line in [
            "port = 0",
            "port = 65536",
            "port = 13172x",
            "off = maybe",
            "units = furlongs",
            "hud_style = 4",
            "font_scale = nan",
            "font_scale = inf",
            "font_scale = 1,5",
            "text_alpha = 0",
            "text_color = red",
            "text_color = #12345",
            "text_color = #fff;}body{display:none",
            "text_color = #ggg",
            "font_file = ..\\secret.ttf",
            "font_file = C:secret.ttf",
            "font_file = /etc/passwd",
            "surprise = 1",
        ] {
            let (s, problems) = with(line);
            assert_eq!(s, Settings::defaults(), "{line}");
            assert_eq!(problems.len(), 1, "{line}");
        }
    }

    #[test]
    fn a_settings_file_from_1_x_still_loads() {
        // Every line 1.1.1 wrote. Dropping a key would warn everybody who upgrades.
        let (s, problems) = with(
            "off = no\n\
             port = 13172\n\
             show_cash = yes\n\
             show_bank = yes\n\
             show_location = yes\n\
             show_speed = yes\n\
             show_fuel = yes\n\
             show_odometer = yes\n\
             show_aviation = yes\n\
             show_staff = yes\n\
             show_els = yes\n\
             els_hold_ms = 5000\n\
             show_footer = yes\n\
             show_players = yes\n\
             show_time = yes\n\
             hide_new = cash,bank,location,compass,brand,speedo,weather,tips,minimapbar,speedsign\n\
             server_name = GTA.WORLD\n\
             gamemode_name = Roleplay\n\
             max_players = 1500\n\
             fuel_label = Fuel\n\
             font_file = gtaw-oldhud.font.ttf\n\
             units = imperial\n\
             font_scale = 1.0\n\
             font_weight = 400\n\
             dock_x = 0.0\n\
             dock_y = 0.0\n\
             text_color = #ffffff\n\
             cash_color = #73ba83\n\
             bank_color = #ffffff\n\
             blue_color = #5db6e5\n\
             yellow_color = #f0c850\n\
             red_color = #e03232\n\
             orange_color = #ff8555\n\
             green_color = #72cc72\n\
             admin_color = #1c8000\n\
             tester_color = #731010\n\
             outline_color = #000000\n\
             outline_width = 1.0\n\
             text_alpha = 0.784\n\
             reconnect_ms = 2000\n\
             heartbeat_ms = 4000\n",
        );
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!(s, Settings::defaults());
    }

    #[test]
    fn names_are_cleaned_and_never_empty() {
        let (s, _) = with("server_name =\ngamemode_name = a\tb\u{7f}c\nfuel_label = \u{1}");
        assert_eq!(s.server_name, "GTA.WORLD");
        assert_eq!(s.gamemode_name, "abc");
        assert_eq!(s.fuel_label, "Fuel");
        let (s, _) = with(&format!("server_name = {}", "\u{e9}".repeat(500)));
        assert_eq!(s.server_name.chars().count(), 64);
    }

    #[test]
    fn the_file_is_written_once_and_never_overwritten() {
        let dir = std::env::temp_dir().join(format!("oldhud-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(Settings::load(&dir), Settings::defaults());
        let path = dir.join(FILE);
        let written = std::fs::read_to_string(&path).unwrap();
        assert_eq!(written.replace("\r\n", "\n"), DEFAULT_TEXT);

        std::fs::write(&path, "port = 9001").unwrap();
        assert_eq!(Settings::load(&dir).port, 9001);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "port = 9001");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
