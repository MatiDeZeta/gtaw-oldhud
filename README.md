<h1 align="center">
  GTA World · OG HUD
</h1>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-blue.svg?style=flat-square" alt="MIT"></a>
  <a href="CHANGELOG.md"><img src="https://img.shields.io/badge/version-2.0.1-8b5cf6?style=flat-square" alt="Version"></a>
  <a href="https://github.com/MatiDeZeta/gtaw-oldhud/actions/workflows/build.yml"><img src="https://img.shields.io/github/actions/workflow/status/MatiDeZeta/gtaw-oldhud/build.yml?style=flat-square&label=build" alt="Build"></a>
  <a href="https://github.com/MatiDeZeta/gtaw-oldhud/releases/latest"><img src="https://img.shields.io/github/downloads/MatiDeZeta/gtaw-oldhud/total?style=flat-square&color=22c55e" alt="Downloads"></a>
  <a href="https://fivem.net/"><img src="https://img.shields.io/badge/FiveM-.asi_plugin-f40552?style=flat-square" alt="FiveM"></a>
  <a href="Cargo.toml"><img src="https://img.shields.io/badge/Rust-no_dependencies-b7410e?style=flat-square&logo=rust&logoColor=white" alt="Rust"></a>
</p>

<p align="center">
  The old GTA World HUD, back on top of the new one — <strong>one file, no companion app, no server resource</strong>.
</p>

> Green cash and white bank at the top right, the direction, area and street beside the minimap, speed, fuel and mileage stacked above them, and the single server line along the bottom. Every line where the old HUD drew it, at the size the old HUD drew it, at any resolution.

> [**ⓘ**](#security) **Security:** the plugin only *listens*. It hooks nothing, patches nothing, calls no game native, never sends a message and talks to exactly one address — `127.0.0.1`.

<p align="center">
  <a href="docs/screenshots/vehicle.jpg"><img src="docs/screenshots/vehicle.jpg" alt="The old HUD drawn by the plugin: cash and bank top right, speed, fuel bar and mileage beside the minimap, the server line along the bottom" width="100%"></a>
  <br><sub>In game, with version 1.1. Version 2.0 draws the text closer to the original:</sub>
</p>

<p align="center">
  <a href="docs/screenshots/styles.png"><img src="docs/screenshots/styles.png" alt="The two styles of old HUD side by side: 3.8 with fuel bars, one divider and a clock, and 2.0 with a fuel percentage, two dividers and no clock" width="100%"></a>
  <br><sub>The two <a href="#which-old-hud">styles</a>, as version 2.0 draws them in a browser at 1920 by 1080</sub>
</p>

<details>
<summary><strong>Layout, as the old HUD drew it</strong></summary>

```
                                                                              $600
                                                                         $118,264



   ┌──────────────┐  MPH 0
   │              │  Fuel ||||||||
   │   minimap    │  29.65 mi.
   │              │
   └──────────────┘   S | Pillbox Hill
                        | Elgin Ave

           GTA.WORLD – Roleplay v3.8.2 – 188/1500 – 14:07
```

</details>

---

## Install

1. Download `gtaw-oldhud.asi` from the [latest release](https://github.com/MatiDeZeta/gtaw-oldhud/releases/latest), or [build it yourself](#building).
2. Drop it into your FiveM `plugins` folder:
   ```
   %LOCALAPPDATA%\FiveM\FiveM.app\plugins\
   ```
   A portable install uses its own `FiveM.app\plugins` instead — `D:\FiveM\FiveM.app\plugins`, say.
3. Launch FiveM and join GTA World. The old HUD appears as soon as the game's HUD is up.
4. Leave GTAW's own `/settings` HUD toggles switched **on**. The plugin makes the current widgets transparent rather than removing them, and that is what keeps their data flowing.

On first run the plugin writes `gtaw-oldhud.settings.txt` next to itself — every option listed, explained and set to its default — and `gtaw-oldhud.log`, recording every connection attempt, install and failure. `gtaw-oldhud.layout.txt` appears once the old HUD has been placed with [`/hudlayout`](#the-layout-editor).

> [**ⓘ**](#settings) Set `hide_new = none` to see both HUDs at once, which is handy for lining things up.

<details>
<summary><strong>More information</strong></summary>

### Why?

GTA World replaced its HUD. Some of us preferred the old one — the plain white text beside the minimap, the green cash figure, the one-line server strip — and there was no client-side way to get it back. This plugin redraws it from the data the current HUD is already being sent, so nothing has to change on the server and nothing has to be hooked in the game.

### Features

1. **Every line of the old HUD** — balances, duty lines, ELS state, aviation line, speed, fuel bar, odometer, compass, area, street and the server line
2. **Measured, not eyeballed** — sizes, baselines and the gaps between letters are fitted to screenshots of the old HUD at two resolutions, and come out within about a pixel of them
3. **Two styles** — the 3.8 look with fuel bars and a clock, and the 2.0 look with a fuel percentage and a divider on both sides of the compass
4. **Your own font** — drop a `.ttf` next to the plugin to draw with the original face; an open one spaced and weighted like it is built in
5. **Listens only** — no hooks, no natives, no memory access, no outbound connection, no update check
6. **Rust, with no dependencies** — not one third-party crate, and unsafe code only in one short file that wraps three Windows calls
7. **Reproducible builds** with signed provenance on every release
8. **Everything is a setting** — units, names, colours, weight, scale, which parts to draw and which current widgets to hide
9. **Placed with `/hudlayout`** — inside the game's own layout editor the old HUD's blocks are dragged, scaled and hidden like any other widget; the result is kept next to the plugin

### How it works

The current HUD is a web page that FiveM renders in an embedded browser. The game sends it messages — `HUD::SET_STATE` for cash, bank, street, zone, the compass letter, the version, the player count and the clock, and `NUI::Speedometer::State` for speed, fuel, the odometer and, in an aircraft, altitude and heading.

The plugin attaches to that browser through the local debugging endpoint FiveM itself opens on `127.0.0.1:13172`, finds the GTAW frame, creates a **private execution context** in it, and installs a stylesheet and one message listener there. The listener reads the messages the page is already receiving and draws its own nodes from them.

```mermaid
flowchart LR
  subgraph game [FiveM]
    Game[Game scripts]
    subgraph cef [Embedded browser]
      Page[GTAW HUD page]
      Old[Old HUD listener]
    end
    CDP[(127.0.0.1:13172)]
  end
  ASI[gtaw-oldhud.asi]
  Game -->|"HUD::SET_STATE<br/>NUI::Speedometer::State"| Page
  Page -.->|window message| Old
  ASI -->|"WebSocket, loopback only"| CDP
  CDP -->|"Page.createIsolatedWorld<br/>Runtime.evaluate"| Old
```

A private context shares the page's DOM but not its variables, so nothing the plugin defines can collide with, or be reached by, the page's own scripts.

### Lifecycle

```mermaid
flowchart TD
    start["Worker thread starts"] --> settings["Write default settings if missing, load them"]
    settings --> off{"off = yes?"}
    off -->|yes| stop["Do nothing"]
    off -->|no| connect["GET /json/list on loopback, pick the target the GTAW frame is in"]
    connect -->|not up yet| wait["Wait reconnect_ms"] --> connect
    connect --> frame["Find the GTAW frame, create a private world"]
    frame --> install["Inject stylesheet + listener"]
    install --> probe["Every heartbeat_ms: is the HUD still on the page?"]
    probe -->|yes| probe
    probe -->|document replaced| connect
    probe -->|nodes removed| install
```

</details>

---

## In game

These were taken with version 1.1.

<table>
  <tr>
    <td width="50%"><a href="docs/screenshots/els.jpg"><img src="docs/screenshots/els.jpg" alt="ELS state shown on the right while stationary in a patrol car"></a></td>
    <td width="50%"><a href="docs/screenshots/aircraft.jpg"><img src="docs/screenshots/aircraft.jpg" alt="Aviation line with altitude and heading in a helicopter"></a></td>
  </tr>
  <tr>
    <td align="center"><sub><b>ELS</b> — the state appears on a change and goes away five seconds later</sub></td>
    <td align="center"><sub><b>Aircraft</b> — <code>ALT / HDG</code> above the speed, with <code>ATC: ONLINE</code> when it is</sub></td>
  </tr>
  <tr>
    <td width="50%"><a href="docs/screenshots/interior.jpg"><img src="docs/screenshots/interior.jpg" alt="Inside a property the interior name replaces the location block"></a></td>
    <td width="50%"><a href="docs/screenshots/admin-duty.jpg"><img src="docs/screenshots/admin-duty.jpg" alt="Admin-Duty drawn in green under the balances"></a></td>
  </tr>
  <tr>
    <td align="center"><sub><b>Interiors</b> — the property name takes the place of the whole location block</sub></td>
    <td align="center"><sub><b>On duty</b> — <code>Admin-Duty</code> / <code>Tester-Duty</code> under the balances, fully opaque like the original</sub></td>
  </tr>
</table>

---

## What it draws

| Shown | Comes from |
|---|---|
| Cash, bank | `HUD::SET_STATE` → `cash`, `bank` |
| Area, street, interior name | `HUD::SET_STATE` → `zone`, `street`, `propertyName` |
| Compass letter | `HUD::SET_STATE` → `cardinal` |
| Version, players, clock | `HUD::SET_STATE` → `version`, `players`, `time` |
| Speed, fuel bar, odometer | `NUI::Speedometer::State` → `speed`, `fuel`, `maxFuel`, `kms`, `measure` |
| `ALT / HDG / ATC` line | `NUI::Speedometer::State` → `isPlane`, `altitude`, `heading`, `atcOnline` |
| `ELS` state | `NUI::Speedometer::State` → `elsVisible`, `elsCode` |
| `Admin-Duty`, `Tester-Duty` | `NUI::Hud::ToggleTip` → `admin`, `support` |
| Minimap position | `NUI::Hud::RadarRect`, big map via `NUI::Hud::ToggleBigmap`; `NUI::Hud::Offset` shifts the whole HUD, as it does the current one |
| Server name, gamemode name, max players | **Not in the HUD data** — set in the settings file |

Updates are **merged**, never replaced: a message that carries only `cash` leaves `bank` alone. A value that has not arrived yet renders as `—`, never as `0` — an unknown balance and a real balance of zero must not look the same. When the plugin attaches mid-session it reads cash, bank, area, street, version, players and clock off the (transparent) current widgets, so they are right immediately instead of after the next update.

Two fields need care: `kms` arrives in **miles** despite its name, so only a metric reading is converted; `speed` arrives in whichever unit `measure` names, so it is converted only when the `units` setting asks for the other one.

One edge needs care too. The minimap rectangle runs down to the bottom of the safe zone, and at the default safe zone that is the bottom edge of the screen — the minimap itself is drawn a little above it. The old HUD's block was measured with its anchor at 0.985 of the screen height, so the anchor never sits below that: hung from the screen's edge instead, the street line would leave the screen. A minimap that really does sit higher is followed.

---

## Settings

Everything lives in `gtaw-oldhud.settings.txt`, written next to the plugin on first run. The headline options:

| Setting | Default | What it does |
|---|---|---|
| `off` | `no` | Disables the plugin without removing the file |
| `hud_style` | `3.8` | Which old HUD to draw, `3.8` or `2.0`. See [below](#which-old-hud) |
| `server_name` | `GTA.WORLD` | Left-hand part of the bottom line |
| `gamemode_name` | `Roleplay` | The gold part of the bottom line |
| `max_players` | `1500` | The denominator in the bottom line |
| `units` | `imperial` | `imperial`, `metric`, or `auto` to follow the in-game speedometer |
| `hide_new` | all ten | Which current widgets to make transparent — `cash,bank,location,compass,brand,speedo,weather,tips,minimapbar,speedsign` — or `none`. `tips` is the row of status icons beside the balances, staff duty badge included; leave it out to keep them |
| `show_*` | `yes` | Which parts to draw: `cash`, `bank`, `location`, `speed`, `fuel`, `odometer`, `aviation`, `staff`, `els`, `footer`, `players`, `time` |
| `els_hold_ms` | `5000` | How long the ELS state stays up after it changes; `0` keeps it up |
| `font_file` | `gtaw-oldhud.font.ttf` | A font next to the `.asi` to draw with, ahead of everything else |
| `font_weight` | `400` | 200 – 700 on the built-in face |
| `font_scale` | `1.0` | Multiplies every text scale; `1.0` is what the old HUD drew at |
| `dock_x`, `dock_y` | `0.0` | Nudge the block beside the minimap, as a fraction of the screen |
| `*_color` | GTA's palette | `#rgb` or `#rrggbb` only |
| `text_alpha` | `0.784` | The alpha the game gave this text — 200 of 255 |

A settings file from 1.x keeps working as it is. `hud_style` is the one new option; add the line to it, or delete the file to have it written again with everything in it.

There are **no per-line size or position settings**. The old HUD's geometry is what makes it the old HUD, so it is built in. To move things anyway, use the game's own layout editor.

### Which old HUD

It changed over the years, and people remember different ones. Both are drawn from screenshots of them:

| | `hud_style = 3.8` | `hud_style = 2.0` |
|---|---|---|
| Fuel | ten bars, one gone for every ten percent | `Fuel 31%` |
| Compass | a divider on its right | a divider on both sides while in a vehicle |
| Server line | en dashes, with the clock | hyphens, no clock |

Everything else is the same in both: the positions, the sizes and the colours.

### The layout editor

`/hudlayout` places the old HUD. The game's editor works on its own widgets — drag, scroll to scale, click the × to hide — and while it is open the old HUD's blocks can be taken hold of the same way, with the same dashed outline, the same wheel, the same cross, and the editor's grid snapping when Snap is on. Seven blocks move as one each: cash, bank, the duty lines, the ELS state, the location block (compass, area and street), the vehicle block (speed, fuel, mileage and the aviation line) and the server line. Blocks that are not up at the time — the vehicle block on foot, the ELS state, the duty lines — are drawn while the editor is open so they can be placed.

**Save** and **Escape** keep what was done, **Cancel** puts it back, and the editor's **Reset** clears the old HUD's layout along with the current one's. A hidden block is drawn faded inside the editor so it can be found and brought back with its cross.

The result is kept in `gtaw-oldhud.layout.txt` next to the plugin — one line per block that is not at rest, as fractions of the screen so it holds at any resolution. The game's own layout lives on the server, per account; the old HUD cannot be registered there and the plugin never sends anything, so this one is per machine. The plugin reads it off the page through the same heartbeat that checks the HUD is still there, and validates every line before writing.

### The font

The old HUD used the game's own HUD face, **Chalet Comprime Cologne Sixty**. It is licensed and cannot be shipped here, so three things are tried in order:

1. **`gtaw-oldhud.font.ttf` next to the `.asi`**, if it is there. `.ttf`, `.otf`, `.woff` and `.woff2` all work and the name is a setting. This is how to get the original face exactly: put your own copy there.
2. **Chalet Comprime Cologne Sixty installed on the machine**, asked for by name.
3. **The face built into the plugin**, which is [Antonio](https://github.com/googlefonts/antonioFont) under the SIL Open Font License, given the original's proportions: how wide and how tall each character is, how thick its strokes are, and how much room it takes. [`tools/build_font.py`](tools/build_font.py) is the whole of that and [`font/`](font/) has what went in and what came out. Only those measurements are taken from the original. No outline of it is copied.

The first two are the exact letter shapes. The third is a close match and not a copy, so if you know the original well you will find letters that differ.

Whichever face is used, the text comes out the right size and the right width, because both are **measured rather than assumed**: canvas text metrics find the font size that gives the cap height the game would have drawn, and any face but the built-in one is squeezed to the same width.

---

## Building

You need [Rust](https://rustup.rs). `rust-toolchain.toml` pins the version, and rustup fetches it the first time.

```sh
cargo xtask build
```

That builds the plugin, copies it to `gtaw-oldhud.asi` and checks the result. There is nothing else to fetch: the project has no dependencies.

- **On Windows** it uses Microsoft's linker, from the free Visual Studio Build Tools with the *Desktop development with C++* workload. This is what releases are built with.
- **On Linux** it cross-compiles with MinGW (`apt install gcc-mingw-w64-x86-64`), which is handy for trying a change out.

| | Windows, MSVC | Linux, MinGW |
|---|---|---|
| C runtime | static | `msvcrt.dll`, which ships with Windows |
| Control Flow Guard | on, in the plugin's own code | **no** |
| CET shadow stack compatible | yes | **no** |
| Imports from System32 only | yes | **no** |
| NX, ASLR, high-entropy ASLR | yes | yes |
| Reproducible | yes | yes |

The check at the end, which `cargo xtask verify <file>` also runs on any `.asi`, confirms a native 64-bit DLL that imports only from Windows itself, with the hardening bits set and a stamp for every game build in [`builds.txt`](builds.txt). FiveM refuses a plugin with no stamp for the build it is running, which looks like "it does nothing" unless you read its console. When Rockstar ships a new build, that file is the only one to change.

### Where things are

| | |
|---|---|
| `src/` | The DLL: `DllMain`, and the three Windows calls it needs. The only unsafe code |
| `core/` | Everything else, with unsafe code forbidden: settings, sockets, the debugger protocol, the log |
| `core/src/hud/` | What is installed into the page: the script, the stylesheet, and the default settings file |
| `xtask/` | The build and its checks |

The part that draws is still JavaScript, and has to be: it runs inside the game's own web page.

### Tests

```sh
cargo test --workspace                                                    # downloads nothing
FUZZ_ITERATIONS=5000000 cargo test --release -p oldhud-core --lib json    # fuzz the JSON reader for longer
```

The end-to-end tests start a real Chrome or Chromium, serve it a page shaped like GTAW's, attach to it with the plugin's own client and check what was drawn and where, to within 0.6 of a pixel. They cover the layout editor, a page that reloads under the plugin, and a frame with and without a process of its own. Without a browser they are skipped; `CHROME` names one that is somewhere unusual.

---

## Troubleshooting

| Symptom | Fix |
|---|---|
| Nothing appears | Read `gtaw-oldhud.log` next to the `.asi`. A fresh log starts with `----- gtaw-oldhud starting -----`; if it does not, the plugin was never loaded |
| No log file at all | The `.asi` is in the wrong folder; or the server runs `sv_pureLevel 2`, which stops FiveM loading plugins; or the game build is newer than the plugin, which FiveM says in its console (F8) as "does not claim to support game build" |
| Log says `Waiting: …` forever | The HUD page is not up yet, or another debugger client holds the target — see below |
| FiveM stops during startup | Remove the `.asi` to confirm; keep the log and the crash dump |
| Text is the wrong width | The face that resolved is far from a condensed one — put a condensed `.ttf` next to the plugin as `gtaw-oldhud.font.ttf` |
| The block beside the minimap is a little high or low | `dock_y = -0.01` lifts it one percent of the screen |
| Both HUDs are visible | `hide_new` was edited; set it back to the default list |
| Warnings about settings in the log | It names the line. Fix it, or delete the file and it is written again |
| `http://localhost:13172` is a blank page | That is FiveM since its 2026 browser update, and has nothing to do with the plugin, which does not use that page |
| Antivirus flags the file | See [docs/antivirus.md](docs/antivirus.md) |

**Running alongside the log parser.** GTAW Log Parser attaches to the same endpoint to capture chat. Each attaches over its own socket and neither can see the other's traffic, so in principle they coexist; recent Chromium allows several debugger clients on one target, older builds allowed one. If chat capture and the old HUD stop working when both run, that is the likely cause and the log will show the failed attach.

Whether a given server permits a plugin in that folder is the server's decision, and this project does not speak for GTA World.

---

<a id="security"></a>

## Security

The plugin is a **passive listener**, and every claim below is readable in the source.

- **Loopback only, by construction.** `127.0.0.1` is a constant in [`core/src/net.rs`](core/src/net.rs) and nothing in that file accepts a host name. The debugger answers with a WebSocket address to connect to; only the target's id is taken from it, and only if it is letters, digits and dashes. These are plain sockets, so no system proxy sees them either.
- **No outbound connection, ever.** There is no update check. A test fails if anything that gets installed contains a URL that is not a `data:` URI, or a call that could make a request.
- **Nothing is hooked, patched or read from memory.** It calls no game native, so it does not depend on `sv_scriptHookAllowed`. It never sends a message and never invokes an interface callback.
- **Memory-safe where it matters.** Everything that reads bytes from a socket or a file is in a crate that forbids unsafe code. What is left is one file, [`src/win.rs`](src/win.rs), with three `kernel32` calls.
- **Next to no supply chain.** `Cargo.lock` lists this project's own three packages and nothing else, a test fails if that changes, and CI builds with cargo's network access switched off. What does come from outside is pinned: every CI action to a commit, and the compiler to a version. A new one has to have been out for seven days first: Dependabot [waits that long](.github/dependabot.yml) to offer an action, and CI refuses a compiler that is any newer.
- **Bounded.** Messages stop at 8 MB, JSON nesting at 64 levels, and a whole exchange at 8 seconds however slowly it arrives. The JSON reader is fuzzed on every test run. If the plugin does hit a bug of its own, its thread logs it and stops, and the game carries on.
- **Settings cannot inject.** Colours are accepted only as `#rgb` or `#rrggbb`; names reach the page as text, never as markup; `font_file` must be a bare file name, never a path, and the file must be a font.
- **Hardened, reproducible binary.** Control Flow Guard, CET, NX, high-entropy ASLR and System32-only imports, checked in CI on the file itself. CI also builds twice in different folders and compares the bytes, and every release carries signed build provenance:
  ```
  gh attestation verify gtaw-oldhud.asi --repo MatiDeZeta/gtaw-oldhud
  ```

Attaching to a browser's debugging port is also something infostealers do, so expect generic machine-learning antivirus detections more than an ordinary mod gets. [docs/antivirus.md](docs/antivirus.md) explains what the detection names mean and what to check instead of counting engines.

---

<sub>

MIT © [MatiDeZeta](https://github.com/MatiDeZeta) · [gtaw-oldhud](https://github.com/MatiDeZeta/gtaw-oldhud) · Not affiliated with GTA World or Cfx.re. Antonio © The Antonio Project Authors, [SIL OFL 1.1](font/OFL.txt).

</sub>
