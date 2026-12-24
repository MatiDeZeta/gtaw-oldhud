//! What gets installed into the page: a stylesheet, a font and one script, joined into a single
//! expression with the settings pasted in as JSON.

use std::{fmt::Write, path::Path};

use crate::{
    VERSION,
    json::quote,
    log::{info, warning},
    settings::{Settings, Style, Units},
    util::{base64, read_file},
};

const SCRIPT: &str = include_str!("hud/hud.js");
const STYLESHEET: &str = include_str!("hud/hud.css");

/// The built-in face. It is compiled in because the plugin fetches nothing, ever; see
/// `tools/build_font.py` for what it is and where it came from.
const FONT: &[u8] = include_bytes!("../../font/oldhud.woff2");
const MAX_USER_FONT: u64 = 4 * 1024 * 1024;

const BUILT_IN_FAMILY: &str = "GTAWOldHudCondensed";
const USER_FAMILY: &str = "GTAWOldHudUser";
/// The game's own HUD face, under the names an installed copy goes by.
const ORIGINAL_FAMILIES: &str = "\"ChaletComprime-CologneSixty\",\
     \"Chalet Comprime Cologne Sixty\",\"ChaletComprimeCologneSixty\"";

/// Is the HUD still on the page? Evaluates to nothing when it is gone, `ok` when it is there, and
/// `ok`, a newline and a layout when the game's editor has moved it since the last time.
pub const PROBE: &str = "(function(){\
     var hud = window.__gtawOldHud;\
     if (!hud || !hud.alive()) return '';\
     var layout = hud.pull();\
     return 'ok' + (layout === null ? '' : '\\n' + layout);\
     })()";

/// The current HUD's widgets, by the names `hide_new` uses.
///
/// They are made transparent rather than removed. A widget that is still laid out still holds the
/// values that were on screen when the plugin attached, and the compass can still be measured to
/// find the minimap.
const WIDGETS: [(&str, &str); 10] = [
    ("cash", ".rightBlockSlot--cash"),
    ("bank", ".rightBlockSlot--bank"),
    ("location", ".locBar"),
    ("compass", ".compassW"),
    ("brand", ".brandBlock"),
    ("speedo", ".spd-root"),
    ("weather", ".wxBar"),
    ("tips", ".tips"),
    ("minimapbar", ".mmb-bar,.mmb-overlay"),
    ("speedsign", ".speedSign"),
];

/// The expression, built once: only the layout changes between one install and the next.
pub struct Payload {
    before_layout: String,
}

impl Payload {
    pub fn new(settings: &Settings, dir: &Path) -> Self {
        let user_font = user_font(settings, dir);
        let fonts = font_stack(user_font.is_some());
        let css = stylesheet(settings, &fonts, user_font.as_deref());

        let mut out = format!("({SCRIPT})({{");
        let mut put = |key: &str, value: String| {
            let _ = write!(out, "{key}:{value},");
        };
        put("version", quote(VERSION));
        put("css", quote(&css));
        put("hideCss", quote(&hide_rules(&settings.hide_new)));
        put("fonts", quote(&fonts));
        put("builtIn", quote(&format!("\"{BUILT_IN_FAMILY}\"")));
        put(
            "style",
            quote(match settings.style {
                Style::V2_0 => "2.0",
                Style::V3_8 => "3.8",
            }),
        );
        put(
            "units",
            quote(match settings.units {
                Units::Imperial => "imperial",
                Units::Metric => "metric",
                Units::Auto => "auto",
            }),
        );
        put("serverName", quote(&settings.server_name));
        put("gamemodeName", quote(&settings.gamemode_name));
        put("fuelLabel", quote(&settings.fuel_label));
        put("maxPlayers", settings.max_players.to_string());
        put("showCash", settings.show_cash.to_string());
        put("showBank", settings.show_bank.to_string());
        put("showLocation", settings.show_location.to_string());
        put("showSpeed", settings.show_speed.to_string());
        put("showFuel", settings.show_fuel.to_string());
        put("showOdometer", settings.show_odometer.to_string());
        put("showAviation", settings.show_aviation.to_string());
        put("showStaff", settings.show_staff.to_string());
        put("showEls", settings.show_els.to_string());
        put("elsHoldMs", settings.els_hold_ms.to_string());
        put("showFooter", settings.show_footer.to_string());
        put("showPlayers", settings.show_players.to_string());
        put("showTime", settings.show_time.to_string());
        put("fontScale", settings.font_scale.to_string());
        put("fontWeight", settings.font_weight.to_string());
        put("outlineWidth", settings.outline_width.to_string());
        put("dockX", settings.dock_x.to_string());
        put("dockY", settings.dock_y.to_string());
        out.push_str("layout:");
        Self { before_layout: out }
    }

    pub fn install(&self, layout: &str) -> String {
        format!("{}{}}})", self.before_layout, quote(layout))
    }
}

fn hide_rules(wanted: &[String]) -> String {
    let selectors: Vec<&str> = WIDGETS
        .iter()
        .filter(|(name, _)| wanted.iter().any(|w| w == name))
        .map(|(_, selector)| *selector)
        .collect();
    if selectors.is_empty() {
        return String::new();
    }
    format!(
        "{}{{opacity:0!important;pointer-events:none!important}}",
        selectors.join(",")
    )
}

/// The user's own font, if there is one next to the plugin, as base64. That is how to get the
/// original face, which is licensed and cannot be shipped.
fn user_font(settings: &Settings, dir: &Path) -> Option<String> {
    if settings.font_file.is_empty() {
        return None;
    }
    let bytes = match read_file(&dir.join(&settings.font_file), MAX_USER_FONT) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => {
            warning!("Could not read {}: {e}", settings.font_file);
            return None;
        }
    };
    let known: [&[u8]; 5] = [b"\0\x01\0\0", b"OTTO", b"true", b"wOFF", b"wOF2"];
    if !known.iter().any(|magic| bytes.starts_with(magic)) {
        warning!("{} is not a font; ignoring it", settings.font_file);
        return None;
    }
    info!(
        "Drawing with {} ({} bytes)",
        settings.font_file,
        bytes.len()
    );
    Some(base64(&bytes))
}

/// The same list goes in the stylesheet and in the script that measures, so the two cannot
/// disagree about which face is being laid out.
fn font_stack(user: bool) -> String {
    let user = if user {
        format!("\"{USER_FAMILY}\",")
    } else {
        String::new()
    };
    format!(
        "{user}{ORIGINAL_FAMILIES},\"{BUILT_IN_FAMILY}\",\
         \"Roboto Condensed\",\"Arial Narrow\",sans-serif"
    )
}

fn stylesheet(settings: &Settings, fonts: &str, user_font: Option<&str>) -> String {
    let mut css = String::new();
    let mut face = |family: &str, weights: &str, data: &str| {
        let _ = writeln!(
            css,
            "@font-face{{font-family:\"{family}\";font-weight:{weights};font-display:block;\
             src:url(data:font/woff2;base64,{data})}}"
        );
    };
    if let Some(data) = user_font {
        // What weights the file holds is not known here. Claiming all of them gets a variable
        // font instanced and a static one drawn as it is.
        face(USER_FAMILY, "100 900", data);
    }
    face(BUILT_IN_FAMILY, "200 700", &base64(FONT));

    css.push_str("#gtaw-oldhud-root{");
    let _ = write!(
        css,
        "--ohud-font:{fonts};--ohud-weight:{};",
        settings.font_weight
    );
    let _ = write!(css, "--ohud-alpha:{};", settings.text_alpha);
    for (name, color) in [
        ("text", &settings.text_color),
        ("cash", &settings.cash_color),
        ("bank", &settings.bank_color),
        ("blue", &settings.blue_color),
        ("yellow", &settings.yellow_color),
        ("red", &settings.red_color),
        ("orange", &settings.orange_color),
        ("green", &settings.green_color),
        ("admin", &settings.admin_color),
        ("tester", &settings.tester_color),
        ("edge", &settings.outline_color),
    ] {
        let _ = write!(css, "--ohud-{name}:{};", color.as_str());
    }
    css.push_str("}\n");
    css.push_str(STYLESHEET);
    css
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(change: impl FnOnce(&mut Settings)) -> String {
        let mut settings = Settings::defaults();
        change(&mut settings);
        Payload::new(&settings, Path::new("/nowhere")).install("cash = 0 0 1 1")
    }

    #[test]
    fn nothing_it_installs_can_make_a_request() {
        let script = build(|_| {});
        for scheme in ["http:", "https:", "ws:", "wss:", "//cdn", "@import"] {
            assert!(!script.contains(scheme), "found {scheme}");
        }
        for call in [
            "fetch(",
            "XMLHttpRequest",
            "WebSocket",
            "sendBeacon",
            "postMessage",
            "eval(",
            "innerHTML",
            "insertAdjacentHTML",
            "document.write",
            "importScripts",
        ] {
            assert!(!script.contains(call), "found {call}");
        }
        assert_eq!(
            script.matches("url(").count(),
            script.matches("url(data:font/woff2;base64,").count()
        );
    }

    #[test]
    fn settings_reach_the_page_as_strings_and_nothing_else() {
        let script = build(|s| {
            s.server_name = "\"});alert(1);//</script>\u{2028}".into();
        });
        assert!(script.contains(r#"serverName:"\"});alert(1);//</script>\u2028","#));
        assert!(script.ends_with("layout:\"cash = 0 0 1 1\"})"));
        assert!(script.starts_with("(// The old HUD"));
    }

    #[test]
    fn only_known_widgets_are_hidden() {
        assert_eq!(hide_rules(&[]), "");
        assert_eq!(hide_rules(&["none".into()]), "");
        assert_eq!(hide_rules(&["body{}".into()]), "");
        assert_eq!(
            hide_rules(&["bank".into(), "cash".into()]),
            ".rightBlockSlot--cash,.rightBlockSlot--bank\
             {opacity:0!important;pointer-events:none!important}"
        );
        let all = &Settings::defaults().hide_new;
        assert!(all.iter().all(|w| WIDGETS.iter().any(|(n, _)| n == w)));
        assert_eq!(all.len(), WIDGETS.len());
    }

    #[test]
    fn a_user_font_goes_first_and_has_to_be_a_font() {
        let dir = std::env::temp_dir().join(format!("oldhud-font-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let settings = Settings::defaults();
        let path = dir.join(&settings.font_file);

        std::fs::write(&path, "[passwords]").unwrap();
        assert!(
            !Payload::new(&settings, &dir)
                .install("")
                .contains(USER_FAMILY)
        );

        std::fs::write(&path, b"OTTOxyz").unwrap();
        let script = Payload::new(&settings, &dir).install("");
        assert!(script.contains(&base64(b"OTTOxyz")));
        assert!(script.contains(&format!("fonts:\"\\\"{USER_FAMILY}\\\",")));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
