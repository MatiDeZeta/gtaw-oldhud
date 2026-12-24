//! Runs the plugin against a real browser: a page that hosts a frame the way FiveM's interface
//! hosts GTA World's, driven by the messages that frame receives in game.
//!
//! Needs Chrome or Chromium, found by itself or named in `CHROME`. Without one these tests pass
//! without doing anything, except in CI, where that is a failure.

use oldhud_core::{
    cdp::{Client, Site},
    payload::{PROBE, Payload},
    settings::Settings,
    supervise,
};
use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicU32, Ordering},
    thread,
    time::{Duration, Instant},
};

const PATIENCE: Duration = Duration::from_secs(20);

/// The current HUD, as far as the plugin reads it. The compass is where a 270 pixel wide minimap
/// ending 299 pixels in would put it.
const FRAME: &str = r#"<!doctype html><meta charset="utf-8"><title>frame</title>
<body style="margin:0;background:#345">
<div class="rightBlockSlot rightBlockSlot--cash"><span class="trVal">$190</span></div>
<div class="rightBlockSlot rightBlockSlot--bank"><span class="trVal">$1.189,256</span></div>
<div class="locBar"><span class="locZone">Davis</span>
  <span class="locStreet">Brouge Avenue / Carson Avenue</span></div>
<div class="wxBar"><span class="wxTime">14:07</span></div>
<div class="compassW" style="position:absolute;left:315.2px;top:800px;width:54px;height:40px"></div>
<div class="brandBlock"><span class="brandVersion">v3.8.2</span>
  <span class="brandPlayers">188</span></div>"#;

/// The size every measurement below is made at.
const W: f64 = 1600.0;
const H: f64 = 900.0;

/// Helpers for reading what was drawn. A line is found by its place in the order the script
/// creates them in, because it gives them no names.
const HELPERS: &str = r#"(() => {
  const LINES = ['cash','bank','admin','tester','els','elsState','compass','left','right','zone',
                 'street','speed','aviation','fuel','odometer','footer'];
  const root = () => document.getElementById('gtaw-oldhud-root');
  const line = (name) => root().children[LINES.indexOf(name)];
  window.T = {
    line, root,
    post: (action, data) => window.postMessage({ action, data }, '*'),
    // The parts of a line, without the outline behind them.
    spans: (name) => [...line(name).children].filter((c) => c.className !== 'ohud-outline'),
    text: (name) => T.spans(name).map((c) => c.textContent).join(''),
    // Drawn or not, for each of the names given.
    shown: (...names) => names.map((n) =>
      line(n).getClientRects().length ? line(n).className.includes('ohud-faded') ? 'faded' : 'yes'
                                      : 'no').join(' '),
    // The colour of each part that says anything.
    parts: (name) => T.spans(name).filter((c) => c.textContent)
      .map((c) => (c.className.replace('ohud-', '') || '-') + ':' + c.textContent).join('|'),
    // Where the text starts, or its middle for a centred line, and where its baseline is.
    at: (name) => {
      const box = line(name).getBoundingClientRect(), mark = document.createElement('i');
      mark.style.cssText = 'display:inline-block;width:0;height:0';
      line(name).append(mark);
      const y = mark.getBoundingClientRect().bottom;
      mark.remove();
      const x = line(name).className.includes('ohud-mid') ? (box.left + box.right) / 2 : box.left;
      return x + ' ' + y;
    },
    // How tall the capitals of a line come out.
    cap: (name) => {
      const ink = document.createElement('canvas').getContext('2d'), s = getComputedStyle(line(name));
      ink.font = s.fontWeight + ' 100px ' + s.fontFamily;
      return String(ink.measureText('H').actualBoundingBoxAscent / 100 * parseFloat(s.fontSize));
    },
    mouse: (name, type, x, y) => line(name).dispatchEvent(new MouseEvent(type,
      { bubbles: true, cancelable: true, button: 0, clientX: x, clientY: y })),
    wheel: (name, dy) => line(name).dispatchEvent(new WheelEvent('wheel',
      { bubbles: true, cancelable: true, deltaY: dy })),
    drag: (name, dx, dy) => { T.mouse(name, 'mousedown', 100, 100);
      T.mouse(name, 'mousemove', 100 + dx, 100 + dy); T.mouse(name, 'mouseup', 0, 0); },
    // The game's layout editor: a toolbar with four buttons, and a grid while snapping is on.
    openEditor: () => { document.body.insertAdjacentHTML('beforeend', `<div class="hle-root">
      <div class="hle-toolbar"><div class="hle-buttons"><button>Save</button><button>Snap</button>
      <button>Reset</button><button>Cancel</button></div></div></div>`); },
    closeEditor: (button) => {
      document.querySelectorAll('.hle-buttons button')[button]?.click();
      document.querySelector('.hle-root').remove(); }
  };
  return 'ready';
})()"#;

fn browser() -> Option<PathBuf> {
    let known = [
        "/usr/bin/google-chrome",
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
        "/opt/pw-browsers/chromium",
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
    ];
    let found = env::var_os("CHROME")
        .map(PathBuf::from)
        .or_else(|| known.iter().map(PathBuf::from).find(|p| p.exists()));
    if found.is_none() {
        assert!(env::var_os("CI").is_none(), "CI has no browser to test in");
        eprintln!("skipped: no Chrome or Chromium found; name one in CHROME");
    }
    found
}

/// A browser showing the page, and the folder a plugin under test keeps its files in.
struct Stage {
    chrome: Child,
    debugger: u16,
    root: String,
    frame: String,
    dir: PathBuf,
}

impl Stage {
    fn open(frame_in_its_own_process: bool) -> Option<Self> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let program = browser()?;
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let dir = env::temp_dir().join(format!("oldhud-stage-{}-{n}", std::process::id()));
        let profile = dir.join("profile");
        fs::create_dir_all(&profile).unwrap();

        // Two names for the same address are two sites, which is what gives the frame a process
        // of its own.
        let port = serve();
        let root = format!("http://127.0.0.1:{port}/root.html");
        let frame = format!("http://localhost:{port}/web/");

        let mut command = Command::new(program);
        command
            .args([
                "--headless=new",
                "--remote-debugging-port=0",
                "--no-sandbox",
            ])
            .args([
                "--no-first-run",
                "--disable-gpu",
                "--hide-scrollbars",
                "--disable-background-networking",
                "--disable-component-update",
            ])
            .args(["--force-device-scale-factor=1", "--window-size=1700,1100"])
            .arg(format!("--user-data-dir={}", profile.display()))
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if !frame_in_its_own_process {
            command.args([
                "--disable-site-isolation-trials",
                "--disable-features=IsolateOrigins,site-per-process",
            ]);
        }
        let chrome = command.arg(&root).spawn().expect("the browser starts");

        let mut stage = Self {
            chrome,
            debugger: 0,
            root,
            frame,
            dir,
        };
        stage.debugger = wait("the debugging port", || {
            let text = fs::read_to_string(profile.join("DevToolsActivePort")).ok()?;
            text.lines().next()?.parse().ok()
        });
        Some(stage)
    }

    fn attach(&self) -> Page {
        let roots = [self.root.as_str()];
        let site = Site {
            roots: &roots,
            frame: &self.frame,
        };
        Page(wait("the frame", || {
            let mut client = Client::connect(self.debugger, &site).ok()?;
            let loaded = client.evaluate("document.readyState").ok()? == "complete";
            loaded.then_some(client)
        }))
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = self.chrome.kill();
        let _ = self.chrome.wait();
        // The browser's helpers can hold on to the profile for a moment.
        for _ in 0..20 {
            if fs::remove_dir_all(&self.dir).is_ok() {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
}

/// Serves the two pages for as long as the test runs, and returns the port.
fn serve() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            thread::spawn(move || {
                let mut request = BufReader::new(&stream).lines().map_while(Result::ok);
                let first = request.next().unwrap_or_default();
                for _ in request.take_while(|line| !line.is_empty()) {}
                let body = if first.contains("/web/") {
                    FRAME.to_owned()
                } else {
                    format!(
                        "<!doctype html><title>root</title><body style=\"margin:0\"><iframe \
                         src=\"http://localhost:{port}/web/index.html\" width={W} height={H} \
                         style=\"border:0\"></iframe>"
                    )
                };
                let _ = write!(
                    &stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n\
                     Content-Length: {}\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    port
}

fn wait<T>(what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = ready() {
            return value;
        }
        assert!(start.elapsed() < PATIENCE, "gave up waiting for {what}");
        thread::sleep(Duration::from_millis(10));
    }
}

/// The frame, through the plugin's own connection to it.
struct Page(Client);

impl Page {
    fn install(&mut self, change: impl FnOnce(&mut Settings)) {
        self.install_with("", change);
    }

    fn install_with(&mut self, layout: &str, change: impl FnOnce(&mut Settings)) {
        let mut settings = Settings::defaults();
        change(&mut settings);
        let payload = Payload::new(&settings, Path::new("/nowhere"));
        let answer = self.0.evaluate(&payload.install(layout)).unwrap();
        assert_eq!(answer, format!("installed {}", oldhud_core::VERSION));
        assert_eq!(self.eval(HELPERS), "ready");
        // The fonts are decoded in the background, and the text is measured again once they are.
        self.is("document.fonts.check('40px GTAWOldHudCondensed')", "true");
    }

    fn eval(&mut self, script: &str) -> String {
        self.0
            .evaluate(script)
            .unwrap_or_else(|e| panic!("{script}: {e}"))
    }

    fn run(&mut self, script: &str) {
        self.eval(&format!("{{ {script} }} ''"));
    }

    fn post(&mut self, action: &str, data: &str) {
        self.run(&format!("T.post('{action}', {data});"));
    }

    /// Waits for an expression to come to a value. Messages and drawing both take a moment.
    fn is(&mut self, script: &str, wanted: &str) {
        let start = Instant::now();
        loop {
            let got = self.eval(&format!("String({script})"));
            if got == wanted {
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "{script}\n  wanted {wanted:?}\n  got    {got:?}"
            );
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn text(&mut self, line: &str, wanted: &str) {
        self.is(&format!("T.text('{line}')"), wanted);
    }

    /// Lets everything sent so far arrive and be drawn.
    fn settle(&mut self) {
        self.run(
            "delete window.settled; window.addEventListener('message', () =>
               requestAnimationFrame(() => requestAnimationFrame(() => { window.settled = 1; })),
               { once: true }); window.postMessage('settle', '*');",
        );
        self.is("window.settled", "1");
    }

    /// Where a line is: its start or centre, and its baseline.
    fn at(&mut self, line: &str) -> (f64, f64) {
        let place = self.eval(&format!("T.at('{line}')"));
        let (x, y) = place.split_once(' ').unwrap();
        (x.parse().unwrap(), y.parse().unwrap())
    }

    fn placed(&mut self, line: &str, x: f64, baseline: f64) {
        self.settle();
        let (at_x, at_y) = self.at(line);
        assert!(
            (at_x - x).abs() < 0.6 && (at_y - baseline).abs() < 0.6,
            "{line} is at {at_x} {at_y} and belongs at {x} {baseline}"
        );
    }

    fn cap(&mut self, line: &str, wanted: f64) {
        self.settle();
        let got: f64 = self.eval(&format!("T.cap('{line}')")).parse().unwrap();
        assert!(
            (got - wanted).abs() < 0.4,
            "{line} has capitals of {got}, not {wanted}"
        );
    }

    fn drive(&mut self, state: &str) {
        self.post("NUI::Speedometer::Show", "{}");
        self.post("NUI::Speedometer::State", state);
    }
}

/// How far below its point the game's text has its baseline, at a text scale.
fn drop(scale: f64) -> f64 {
    (0.0485 * scale + 0.0017) * H
}

/// Every test starts here. Nothing to run in is not a failure.
fn stage() -> Option<(Stage, Page)> {
    let stage = Stage::open(true)?;
    let page = stage.attach();
    Some((stage, page))
}

#[test]
fn it_attaches_whether_or_not_the_frame_has_its_own_process() {
    for own_process in [true, false] {
        let Some(stage) = Stage::open(own_process) else {
            return;
        };
        let mut page = stage.attach();
        assert_eq!(page.0.frame_url(), format!("{}index.html", stage.frame));
        page.install(|_| {});
        page.text("cash", "$190");
        // The world is private: the page shares the nodes and sees none of the variables.
        page.run(
            "const s = document.createElement('script');
             s.textContent = 'document.title = typeof window.__gtawOldHud + typeof window.T';
             document.body.append(s);",
        );
        page.is("document.title", "undefinedundefined");
        page.is("typeof window.__gtawOldHud", "object");
    }
}

#[test]
fn what_it_says() {
    let Some((_stage, mut page)) = stage() else {
        return;
    };
    page.install(|_| {});

    // Seeded from what the current HUD was showing.
    page.text("cash", "$190");
    page.text("bank", "$1,189,256");
    page.text("zone", "Davis");
    page.text("street", "Brouge Avenue / Carson Avenue");
    page.text("footer", "GTA.WORLD – Roleplay v3.8.2 – 188/1500 – 14:07");
    page.is(
        "T.parts('footer')",
        "-:GTA.WORLD – |yellow:Roleplay v3.8.2|-: – 188/1500 – 14:07",
    );
    page.is(
        "T.shown('compass','right','speed','admin','els')",
        "no no no no no",
    );

    // Merged, never replaced, whether it arrives alone, in a batch or as text.
    page.post("HUD::SET_STATE", "{ cash: 250, cardinal: 'N' }");
    page.text("cash", "$250");
    page.text("bank", "$1,189,256");
    page.is("T.shown('left','compass','right')", "no yes yes");
    page.post(
        "NUI::Global::Batch",
        "[{ action: 'HUD::SET_STATE', data: { cash: -1000 } }, null,
          { action: 'HUD::SET_STATE', data: { version: '3.8.3' } }]",
    );
    page.text("cash", "$-1,000");
    page.is("T.text('footer').includes('Roleplay v3.8.3 – ')", "true");
    page.run(r#"window.postMessage('{"action":"HUD::SET_STATE","data":{"bank":5}}', '*');"#);
    page.text("bank", "$5");

    // Anything else is ignored.
    page.run(
        "for (const junk of [null, 7, 'not json', '{', [], { action: 'toString', data: 1 },
                             { action: '__proto__' }, { action: 'HUD::SET_STATE', data: null },
                             { action: 'HUD::SET_STATE', data: 'cash' },
                             { action: 'NUI::Global::Batch', data: 'x' },
                             { action: 'Other', data: { cash: 9 } }])
           window.postMessage(junk, '*');",
    );
    page.settle();
    page.text("cash", "$-1,000");

    // A property takes the place of the whole block, on the street's line.
    page.post("HUD::SET_STATE", "{ propertyName: 'Mirror Place 14' }");
    page.text("street", "Mirror Place 14");
    page.is("T.shown('zone','compass','right','street')", "no no no yes");
    page.post("HUD::SET_STATE", "{ propertyName: null }");
    page.text("street", "Brouge Avenue / Carson Avenue");

    // A vehicle, on the ground and off it.
    page.drive("{ speed: 47.4, kms: 1.0823, measure: false, fuel: 85, maxFuel: 100 }");
    page.is("T.parts('speed')", "-:MPH |blue:47");
    page.text("odometer", "1.08 mi.");
    page.is(
        "T.shown('speed','fuel','odometer','aviation','left')",
        "yes yes yes no no",
    );
    page.drive("{ isPlane: true, altitude: 412.4, heading: -45.2, atcOnline: true }");
    page.is(
        "T.parts('aviation')",
        "-:ALT: |blue:412|-: ft. / HDG: |blue:315|-: / ATC: |green:ONLINE",
    );
    page.post("NUI::Speedometer::State", "{ kms: 0.001 }");
    page.is("T.shown('odometer')", "no");
    page.post("NUI::Speedometer::State", "{ kms: 50000 }");
    page.is("T.shown('odometer')", "no");

    // Getting into the next one starts from a clean reading.
    page.post("NUI::Speedometer::Hide", "undefined");
    page.is(
        "T.shown('speed','fuel','odometer','aviation')",
        "no no no no",
    );
    page.post("NUI::Speedometer::Show", "{ speed: 12 }");
    page.text("speed", "MPH 12");
    page.text("aviation", "ALT: 0 ft. / HDG: 0 / ATC: ONLINE");

    // On duty.
    page.post("NUI::Hud::ToggleTip", "{ tip: 'admin', visible: true }");
    page.post("NUI::Hud::ToggleTip", "{ tip: 'support', visible: true }");
    page.post(
        "NUI::Hud::ToggleTip",
        "{ tip: 'constructor', visible: true }",
    );
    page.is("T.shown('admin','tester')", "yes yes");
    page.is(
        "T.text('admin') + T.text('tester')",
        "Admin-DutyTester-Duty",
    );

    // Nothing received yet is a dash and never a zero.
    page.run("document.querySelectorAll('.trVal').forEach((n) => n.remove());");
    page.install(|_| {});
    page.text("cash", "—");
    page.post("HUD::SET_STATE", "{ cash: 0 }");
    page.text("cash", "$0");
    page.text("bank", "—");
}

#[test]
fn fuel_and_units_and_the_two_styles() {
    use oldhud_core::settings::{Style, Units};
    let Some((_stage, mut page)) = stage() else {
        return;
    };

    page.install(|_| {});
    page.drive("{ speed: 30 }");
    page.is("T.shown('speed','fuel')", "yes no");
    for (fuel, parts) in [
        (100, "-:Fuel |red:|||orange:||||green:|||||"),
        (90, "-:Fuel |red:|||orange:||||green:||||"),
        (45, "-:Fuel |red:|||orange:|||"),
        (5, "-:Fuel |red:|"),
        (0, "-:Fuel |red:EMPTY"),
    ] {
        page.post(
            "NUI::Speedometer::State",
            &format!("{{ fuel: {fuel}, maxFuel: 100 }}"),
        );
        page.is("T.parts('fuel')", parts);
    }
    page.post("NUI::Speedometer::State", "{ fuel: 48, maxFuel: 60 }");
    page.text("fuel", "Fuel ||||||||");

    // The first screenshot: a percentage in one colour, a divider on both sides, no clock.
    page.install(|s| s.style = Style::V2_0);
    page.post("HUD::SET_STATE", "{ cardinal: 'NW' }");
    page.is("T.shown('left','compass','right')", "no yes yes");
    page.drive("{ speed: 95, kms: 8851.14, fuel: 31, maxFuel: 100 }");
    page.is("T.parts('fuel')", "-:Fuel |orange:31%");
    page.is("T.shown('left','compass','right')", "yes yes yes");
    page.text("footer", "GTA.WORLD - Roleplay v3.8.2 - 188/1500");
    for (fuel, parts) in [
        (100, "green:100%"),
        (51, "green:51%"),
        (50, "orange:50%"),
        (21, "orange:21%"),
        (20, "red:20%"),
    ] {
        page.post("NUI::Speedometer::State", &format!("{{ fuel: {fuel} }}"));
        page.is("T.parts('fuel')", &format!("-:Fuel |{parts}"));
    }

    // The odometer always arrives in miles; the speed in whichever unit it says.
    page.install(|s| s.units = Units::Auto);
    page.drive("{ speed: 76, kms: 1.0823, measure: true }");
    page.text("speed", "KMH 76");
    page.text("odometer", "1.74 km.");
    page.install(|s| s.units = Units::Metric);
    page.drive("{ speed: 47, kms: 1, measure: false }");
    page.text("speed", "KMH 76");
}

#[test]
fn the_els_state_goes_away_again() {
    let Some((_stage, mut page)) = stage() else {
        return;
    };
    page.install(|s| s.els_hold_ms = 0);
    page.drive("{ elsVisible: true, elsCode: 1 }");
    page.is(
        "T.parts('els') + ' ' + T.parts('elsState')",
        "-:ELS red:OFF",
    );
    page.post("NUI::Speedometer::State", "{ elsCode: 2 }");
    page.is("T.parts('elsState')", "yellow:LIGHTS");
    page.post("NUI::Speedometer::State", "{ elsCode: 3 }");
    page.is("T.parts('elsState')", "green:SIREN");
    page.is("T.shown('els','elsState')", "yes yes");
    page.post("NUI::Speedometer::Show", "{}");
    page.is("T.shown('els','elsState')", "no no");

    page.install(|s| s.els_hold_ms = 700);
    page.drive("{ elsVisible: true, elsCode: 3 }");
    page.is("T.shown('els')", "yes");
    page.is("T.shown('els')", "no");
    // Saying the same thing again does not bring it back. A change does.
    page.post(
        "NUI::Speedometer::State",
        "{ elsVisible: true, elsCode: 3 }",
    );
    page.settle();
    page.is("T.shown('els')", "no");
    page.post("NUI::Speedometer::State", "{ elsCode: 2 }");
    page.is("T.shown('els')", "yes");
}

#[test]
fn where_everything_goes() {
    let Some((_stage, mut page)) = stage() else {
        return;
    };
    let (floor, inset) = (0.985 * H, 0.0008);
    page.install(|_| {});
    page.post("HUD::SET_STATE", "{ cardinal: 'N', bank: 189256 }");
    page.drive("{ speed: 1, kms: 1, fuel: 50, isPlane: true, elsVisible: true }");
    page.post("NUI::Hud::ToggleTip", "{ tip: 'admin', visible: true }");

    // Against the screen. The balances share one centre, and the capitals are the game's size.
    let money = W * (1.0 - 70.0 / 1920.0);
    page.placed("cash", money, 0.060 * H + drop(0.8));
    page.placed("bank", money, 0.100 * H + drop(0.7));
    page.placed("admin", money, 0.140 * H + drop(0.5));
    page.placed("footer", W / 2.0, H * (1.0 - 35.0 / 1080.0) + drop(0.45));
    page.cap("cash", 0.0358 * 0.8 * H);
    page.cap("footer", 0.0358 * 0.45 * H);

    // Against the minimap: worked out from the compass at first.
    page.placed(
        "speed",
        299.0 + (0.006 + inset) * W,
        floor - 0.165 * H + drop(0.8),
    );
    // Then from the rectangle the game sends, which it insets by 2.9% of its width.
    let radar = "{ left: 20, top: 725, width: 325, height: 155, screenW: 1600, screenH: 900 }";
    let (right, bottom) = (20.0 + 325.0 * 1.029, 880.0);
    page.post("NUI::Hud::RadarRect", radar);
    for (line, x, y, scale) in [
        ("aviation", 0.006, 0.205, 0.8),
        ("speed", 0.006, 0.165, 0.8),
        ("fuel", 0.006, 0.125, 0.8),
        ("odometer", 0.006, 0.085, 0.8),
        ("compass", 0.024, 0.046, 1.0),
        ("right", 0.038, 0.045, 1.0),
        ("zone", 0.045, 0.040, 0.5),
        ("street", 0.045, 0.016, 0.4),
    ] {
        page.placed(line, right + (x + inset) * W, bottom - y * H + drop(scale));
        page.cap(line, 0.0358 * scale * H);
    }
    page.placed("els", money, bottom - 0.18 * H + drop(0.6));
    page.placed(
        "elsState",
        money,
        bottom - 0.18 * H + 0.07 * 0.6 * H + drop(0.6),
    );

    page.post("NUI::Hud::ToggleBigmap", "{ active: true }");
    page.settle();
    let speed = (right + (0.006 + inset) * W, bottom - 0.165 * H + drop(0.8));
    page.placed("speed", speed.0 + 0.089 * W, speed.1);
    page.post("NUI::Hud::ToggleBigmap", "{ active: false }");

    // Half the resolution reported is the same place on screen.
    page.post(
        "NUI::Hud::RadarRect",
        "{ left: 10, top: 362.5, width: 162.5, height: 77.5, screenW: 800, screenH: 450 }",
    );
    page.placed("speed", speed.0, speed.1);

    // A rectangle that runs to the bottom of the screen does not take the text down with it.
    page.post(
        "NUI::Hud::RadarRect",
        "{ left: 20, top: 700, width: 325, height: 200, screenW: 1600, screenH: 900 }",
    );
    page.placed("speed", speed.0, floor - 0.165 * H + drop(0.8));

    // The game's nudge moves everything, the balances included.
    page.post("NUI::Hud::Offset", "{ x: 0.1, y: -0.02 }");
    page.placed("cash", money + 0.1 * W, 0.040 * H + drop(0.8));
    page.post("NUI::Hud::Offset", "{ x: 0, y: 0 }");

    // A balance too long for its place is pushed in from the edge of the screen.
    page.post("HUD::SET_STATE", "{ cash: 1234567890, bank: 5 }");
    page.settle();
    let clear = page.eval("String(T.line('cash').getBoundingClientRect().right)");
    let clear: f64 = clear.parse().unwrap();
    assert!((clear - W * (1.0 - 13.0 / 1920.0)).abs() < 0.6, "{clear}");
    page.placed("bank", money, 0.100 * H + drop(0.7));

    // A rectangle that makes no sense falls back to the compass, and so does one the player has
    // moved and enlarged, with both taken back out.
    page.post(
        "NUI::Hud::RadarRect",
        "{ left: 0, top: 0, width: 0, height: 0 }",
    );
    page.placed(
        "speed",
        299.0 + (0.006 + inset) * W,
        floor - 0.165 * H + drop(0.8),
    );
    page.run(
        "const c = document.querySelector('.compassW');
         c.style.transformOrigin = '0 100%'; c.style.transform = 'translate(20px, 0px) scale(1.5)';",
    );
    page.run("window.dispatchEvent(new Event('resize'));");
    page.placed(
        "speed",
        299.0 + (0.006 + inset) * W,
        floor - 0.165 * H + drop(0.8),
    );

    // With no minimap anywhere there is nothing to dock to, and the rest is still drawn.
    page.run("document.querySelector('.compassW').remove();");
    page.run("window.dispatchEvent(new Event('resize'));");
    page.is(
        "T.shown('speed','street','compass','cash','footer')",
        "no no no yes yes",
    );
}

#[test]
fn it_comes_and_goes_with_the_games_own_hud() {
    let Some((_stage, mut page)) = stage() else {
        return;
    };
    page.install(|_| {});
    let hidden = |name: &str| format!("getComputedStyle(document.querySelector('{name}')).opacity");
    for widget in [".rightBlockSlot--cash", ".locBar", ".compassW", ".wxBar"] {
        page.is(&hidden(widget), "0");
    }
    page.is("T.root().style.opacity", "1");
    for (action, off, on) in [
        (
            "NUI::Hud::PauseMenu",
            "{ active: true }",
            "{ active: false }",
        ),
        ("SET_HUD_VISIBLE", "false", "true"),
        (
            "NUI::Hud::InactiveFade",
            "{ opaque: false, ms: 400 }",
            "{ opaque: true }",
        ),
    ] {
        page.post(action, off);
        page.is("T.root().style.opacity", "0");
        page.post(action, on);
        page.is("T.root().style.opacity", "1");
    }

    page.install(|s| {
        s.show_cash = false;
        s.show_location = false;
        s.show_players = false;
        s.show_time = false;
        s.server_name = "<b>GTAW.ES</b>".into();
        s.hide_new = vec!["cash".into()];
    });
    page.is("T.shown('cash','bank','zone','street')", "no yes no no");
    page.text("footer", "<b>GTAW.ES</b> – Roleplay v3.8.2");
    page.is(&hidden(".rightBlockSlot--cash"), "0");
    page.is(&hidden(".locBar"), "1");

    // The heartbeat puts back what the page threw away, and reports a script that is gone.
    let alive = |page: &mut Page| page.0.evaluate(PROBE).unwrap();
    page.run("T.root().remove(); document.getElementById('gtaw-oldhud-style').remove();");
    assert_eq!(alive(&mut page), "ok");
    page.is(
        "!!T.root() && !!document.getElementById('gtaw-oldhud-style')",
        "true",
    );
    page.run("window.__gtawOldHud.destroy();");
    page.is("document.querySelectorAll('[id^=gtaw-oldhud]').length", "0");
    page.is(&hidden(".rightBlockSlot--cash"), "1");
    assert_eq!(alive(&mut page), "");
}

#[test]
fn it_is_placed_inside_the_games_layout_editor() {
    let Some((_stage, mut page)) = stage() else {
        return;
    };
    let pull = |page: &mut Page| page.0.evaluate(PROBE).unwrap();
    page.install(|_| {});
    page.settle();
    assert_eq!(pull(&mut page), "ok");
    let (cash, street, zone) = (page.at("cash"), page.at("street"), page.at("zone"));

    // Everything is up while it is open, so that it can be placed.
    page.run("T.openEditor();");
    page.is("T.root().className", "ohud-editing");
    page.is(
        "T.shown('els','speed','admin','aviation')",
        "yes yes yes yes",
    );

    page.run("T.drag('cash', 12, -30);");
    page.placed("cash", cash.0 + 12.0, cash.1 - 30.0);
    page.run(
        "const g = document.createElement('div'); g.className = 'hle-grid';
         document.body.append(g); T.drag('bank', 23, 0); g.remove();",
    );
    page.settle();
    assert!(
        (page.at("bank").0 - cash.0 - 20.0).abs() < 0.6,
        "it snaps to the grid"
    );

    // The location is one block: it scales and moves together.
    page.run("T.wheel('street', -100); T.wheel('street', -100);");
    page.cap("street", 0.0358 * 0.4 * 1.1 * H);
    page.cap("zone", 0.0358 * 0.5 * 1.1 * H);
    page.run("T.drag('zone', -8, 5);");
    page.settle();
    assert!((page.at("street").0 - street.0 + 8.0).abs() < 0.6);
    assert!((page.at("zone").0 - zone.0 + 8.0).abs() < 0.6);

    // The cross hides a block, which stays on screen faded until the editor closes.
    page.run(
        "T.line('footer').querySelector('.ohud-x').dispatchEvent(
           new MouseEvent('mousedown', { bubbles: true, button: 0 }));",
    );
    page.is("T.shown('footer')", "faded");
    page.run("T.closeEditor(0);");
    page.is("T.root().className", "");
    page.is("T.shown('footer','cash','els')", "no yes no");
    let saved = format!(
        "cash = {:.5} {:.5} 1.00 0\nbank = {:.5} 0.00000 1.00 0\n\
         location = {:.5} {:.5} 1.10 0\nfooter = 0.00000 0.00000 1.00 1",
        12.0 / W,
        -30.0 / H,
        20.0 / W,
        -8.0 / W,
        5.0 / H
    );
    assert_eq!(pull(&mut page), format!("ok\n{saved}"));
    assert_eq!(pull(&mut page), "ok", "it is handed over once");
    assert!(oldhud_core::layout::is_valid(&saved));

    // A saved layout is where the next install starts, without anything it should not hold.
    page.install_with(&format!("{saved}\nchat = 0 0 1 0\nels = 9 0 1 x"), |_| {});
    page.placed("cash", cash.0 + 12.0, cash.1 - 30.0);
    page.is("T.shown('footer')", "no");

    // Cancel puts it back the way it was found.
    page.run("T.openEditor();");
    page.is("T.root().className", "ohud-editing");
    page.run("T.drag('cash', 300, 0); T.closeEditor(3);");
    page.is("T.root().className", "");
    page.placed("cash", cash.0 + 12.0, cash.1 - 30.0);
    assert_eq!(pull(&mut page), "ok");

    // Reset empties it, and that is kept too.
    page.run("T.openEditor();");
    page.is("T.root().className", "ohud-editing");
    page.run("document.querySelectorAll('.hle-buttons button')[2].click();");
    page.placed("cash", cash.0, cash.1);
    page.run("T.closeEditor(0);");
    page.is("T.root().className", "");
    page.is("T.shown('footer')", "yes");
    assert_eq!(pull(&mut page), "ok\n");
}

/// The plugin as it runs in game, start to finish: a settings file, the worker's own loop, a
/// page that reloads under it and a layout saved to disk.
#[test]
fn the_worker_installs_it_and_keeps_it_there() {
    let Some((stage, mut page)) = stage() else {
        return;
    };
    let dir = stage.dir.join("plugins");
    fs::create_dir_all(&dir).unwrap();
    let settings = format!(
        "port = {}\nserver_name = GTAW.ES\nreconnect_ms = 250\nheartbeat_ms = 500",
        stage.debugger
    );
    fs::write(dir.join("gtaw-oldhud.settings.txt"), settings).unwrap();
    fs::write(dir.join("gtaw-oldhud.layout.txt"), "bank = 0 0 1 1").unwrap();
    {
        let (dir, root, frame) = (dir.clone(), stage.root.clone(), stage.frame.clone());
        thread::spawn(move || {
            let site = Site {
                roots: &[root.as_str()],
                frame: &frame,
            };
            supervise(&dir, &site);
        });
    }
    let footer = "document.getElementById('gtaw-oldhud-root')?.textContent.includes('GTAW.ES – ')";
    page.is(footer, "true");

    // The document goes, the plugin's world with it, and the HUD comes back in the next one.
    page.run("setTimeout(() => location.reload(), 0);");
    wait("the world to go", || page.0.evaluate("1").err());
    let mut page = stage.attach();
    page.is(footer, "true");
    assert_eq!(page.eval(HELPERS), "ready");
    page.is("T.shown('cash','bank')", "yes no");

    // The editor's result ends up in the file.
    page.run("T.openEditor();");
    page.is("T.root().className", "ohud-editing");
    page.run("T.drag('cash', 16, 9);");
    page.run("T.closeEditor(0);");
    let wanted = "cash = 0.01000 0.01000 1.00 0\r\nbank = 0.00000 0.00000 1.00 1\r\n";
    wait("the layout to be saved", || {
        let text = fs::read_to_string(dir.join("gtaw-oldhud.layout.txt")).ok()?;
        (text == wanted).then_some(())
    });
}

/// The built-in face has the original's proportions, and the outline is one see-through layer.
#[test]
fn how_the_text_is_drawn() {
    let Some((_stage, mut page)) = stage() else {
        return;
    };
    page.install(|_| {});

    // Widths in capital heights, which are the original's own.
    page.is("document.fonts.check('40px GTAWOldHudCondensed')", "true");
    for (text, wanted) in [("H", 0.580), ("$189,256", 3.753), ("Davis", 2.219)] {
        let got = page.eval(&format!(
            "{{ const ink = document.createElement('canvas').getContext('2d');
             ink.font = '400 1000px GTAWOldHudCondensed';
             String(ink.measureText('{text}').width / ink.measureText('H').actualBoundingBoxAscent) }}"
        ));
        let got: f64 = got.parse().unwrap();
        assert!(
            (got - wanted).abs() < 0.01,
            "{text} is {got} wide, not {wanted}"
        );
    }

    let outline = "T.line('speed').querySelector('.ohud-outline')";
    page.drive("{ speed: 12, kms: 1, fuel: 50 }");
    page.is(&format!("{outline}.textContent"), "MPH 12");
    page.post("NUI::Speedometer::State", "{ speed: 13 }");
    page.is(&format!("{outline}.textContent"), "MPH 13");
    let style = format!("getComputedStyle({outline})");
    page.is(&format!("{style}.opacity"), "0.6");
    page.is(&format!("{style}.color"), "rgba(0, 0, 0, 0)");
    // Eight copies, straight up being as far as the outline reaches: 1.75 pixels at 900.
    page.is(
        &format!("String({style}.textShadow.split('rgb').length - 1)"),
        "8",
    );
    page.is(
        &format!("String({style}.textShadow.includes(' 0px -1.75px 0px'))"),
        "true",
    );
}
