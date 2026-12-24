# Changelog

## v2.0.1

2.0.0 looked bolder than the old HUD did. Settings and layout files keep working as they are.

- **Lighter strokes.** The built-in face was 11% too heavy.
- **The right proportions.** Every character now has the width, height and spacing the original had.
  Small letters were 7% too tall, the tails of g, p and y were half as long as they should be, and
  full stops were too small.
- **A softer outline.** It was a thin line of solid black, which made the text look bolder still. The
  old HUD's was wider and see-through, and grew with the screen, and now this one is and does.
  `outline_width` multiplies it, and `1.0` is the old HUD's.
- **The original font is spaced as the game spaced it.** With your own `gtaw-oldhud.font.ttf`, pairs of
  letters were pulled together in a way the game never did, and long lines came out too short.

## v2.0.0

Rewritten in Rust, and redrawn from measurements of the old HUD. Settings and layout files from
1.x keep working as they are.

**How it looks**

- **Every size and position was measured again**, on screenshots of the old HUD at 1280x720 and
  1600x900. Capitals are 4% taller than 1.1.1 drew them, every line sits on the baseline the
  original had, and the text beside the minimap starts where the original's did. Against those
  screenshots the text now lands within about a pixel.
- **A new built-in face.** Oswald is replaced by Antonio, which is much closer to the original's
  letters, with its weight, its width and the gap after each letter set to what was measured.
  `font_weight = 400` still means "as the old HUD drew it". Your own
  `gtaw-oldhud.font.ttf` is still used ahead of it.
- **Two styles, `hud_style = 3.8` and `hud_style = 2.0`.** 3.8, the default, has fuel bars, one
  divider beside the compass letter and the clock. 2.0 has `Fuel 31%`, a divider on both sides of
  the compass letter in a vehicle, and a server line with hyphens and no clock.
- The server line is separated by en dashes, not em dashes, and there is no longer a divider to
  the left of the compass letter in the 3.8 style.
- The fuel bars and the dividers run from the baseline to just above the capitals.
- **A long balance no longer runs off the screen.** It is pushed in from the right until it clears
  the edge.

Several of these were first worked out by [chaseyuu](https://github.com/chaseyuu) in
[#1](https://github.com/MatiDeZeta/gtaw-oldhud/pull/1). Measuring separately gave nearly the same
numbers.

**Security**

- **No unsafe code outside one short file.** Everything that reads bytes off a socket or a disk is
  in a crate that forbids it.
- **Still no dependencies**, now without WinHTTP either. The loopback address is a constant: there is
  no longer a WebSocket address to check, because only the target's id is taken from it.
- Every exchange with the browser has one deadline for the whole of it, so an endpoint that
  answers a byte at a time cannot hold the plugin up.
- The release build adds CET shadow stack compatibility and resolves its imports from System32
  only, so a DLL left next to the game cannot stand in for a system one.
- A bug in the plugin is caught, written to the log and ends its thread. It does not end the game.
- CI pins every action to a commit, gives each job only the permissions it needs, builds with
  cargo's network access switched off, and loads the finished plugin on Windows before it is
  published. A new version of an action or the compiler is not used until it has been out for
  seven days.

**Speed**

- A message now changes the text nodes whose text changed and nothing else. Positions are worked
  out only when the screen, the minimap, the font or the layout does.
- After the interface reloads, the plugin reattaches at the next heartbeat instead of waiting out
  a retry first.

**Under the hood**

- Works with the browser FiveM moved to in 2026, where the GTA World frame can be given a process of
  its own.
- The tests run the plugin against a real Chrome rather than a stand-in for one.
- `cargo xtask build` replaces `build.bat` and `build-mingw.sh`.

## v1.1.1

- **The private execution context is created without universal access.** The injected script
  only ever touches the DOM of the frame it lives in, so the flag granted it cross-origin
  privileges it never used. Least privilege; no behaviour changes.

## v1.1.0

- **`/hudlayout` places the old HUD itself.** While the game's layout editor is open the old
  HUD's blocks — cash, bank, the duty lines, the ELS state, the location block, the vehicle
  block and the server line — are outlined and can be dragged, scaled with the wheel and hidden
  with their cross, the same as the current widgets, with the editor's snapping when Snap is on.
  Save and Escape keep it, Cancel puts it back, Reset clears it. The result is kept in
  `gtaw-oldhud.layout.txt` next to the plugin, read off the page through the heartbeat and
  validated before it is written; nothing is sent. This replaces 1.0.1's arrangement, where the
  old lines followed the current widgets around instead.

## v1.0.1

- **The location block no longer runs off the bottom of the screen.** The minimap rectangle the
  game reports runs down to the bottom of the safe zone, and at the default safe zone that is the
  bottom edge of the screen; the block was hung from it, and on a 1080p screen the street line
  was drawn half off the screen. The anchor now never sits below 0.985 of the screen height,
  which is where the old HUD's block was measured, while a minimap that really does sit higher is
  still followed.

- **The balances and the server line sit where the old HUD put them at every resolution.** Both
  are placed in the game's own normalised coordinates — 70px in from the right and 35px up from
  the bottom at 1920 by 1080, scaling with the screen — rather than a flat pixel inset below 1920
  wide. Nothing moves at 1920 by 1080 or above.

- **Getting into a vehicle starts from a clean reading.** Speed, altitude, heading and the ELS
  state reset on entering a vehicle, as they do in the current HUD, so the last patrol car's ELS
  state no longer follows you into the next car (visible with `els_hold_ms = 0`).

- **A heading is drawn as a bearing**, 0 to 359, so a negative reading or one past a full turn
  is not shown as such.

- **Balances seeded from the screen are read whatever the client's locale.** The current HUD
  writes them with the client's own thousands separator, and `$1.234.567` was read as `$1`.

- **The game's HUD nudge moves the whole of the old HUD**, as it moves the whole of the current
  one; before, only the balances followed it.

- **A window resize re-derives the minimap rectangle** from the game's numbers instead of keeping
  the one scaled for the old size.

- **The log no longer calls an install done when the interface's document was not built yet.**
  It waits and retries, once per `reconnect_ms`, and says so once.

- The settings file says what `tips` in `hide_new` covers: the row of status icons beside the
  balances — a new notification, bleeding, drugged — and the staff duty badge, not the badge
  alone.

## v1.0.0

First release. Draws GTA World's old HUD in FiveM from the data the current HUD is already being
sent, as a single `.asi` in the `plugins` folder.

- **Everything the old HUD drew.** Green cash and white bank at the top right; the compass
  letter, area and street docked beside the minimap with both dividers; speed, the ten-segment
  fuel bar and the odometer stacked above them; the `ALT / HDG / ATC` line in an aircraft; the
  `ELS` state that appears on a change and goes away five seconds later; `Admin-Duty` and
  `Tester-Duty` under the balances; and the single `GTA.WORLD — Roleplay v… — n/1500 — hh:mm`
  line along the bottom.

- **Placed the way the old HUD placed it.** Every line sits at its own offset from the minimap's
  corner, as a fraction of the screen, at the game's own text scale. Cap heights are matched with
  canvas text metrics and the face is squeezed to the old HUD's proportions, so the text is the
  right size and the right width at any resolution. The big map slides the block across, as it
  did before.

- **The font.** The game's own HUD face is licensed and is not shipped. A copy you put next to
  the `.asi` is used first, then an installed copy, then **Oswald** (SIL OFL), compiled into the
  plugin as a variable font so `font_weight` picks a real instance from 200 to 700.

- **Listens only.** It attaches to FiveM's own local debugging endpoint on loopback, installs a
  stylesheet and one message listener in a private execution context, and draws from the messages
  the HUD is already receiving. It never sends a message, never calls a game native, never reads
  or writes game memory, hooks nothing, and makes no outbound connection of any kind.

- **No dependencies.** WinHTTP for the socket, a JSON reader written for this and fuzzed under
  AddressSanitizer and UndefinedBehaviorSanitizer, and nothing else. Nothing is downloaded at
  build time or at run time, and there is no update check.

- **Configurable** from a plain text settings file written next to the plugin on first run: which
  parts to draw, which current widgets to hide, units, server and gamemode names, colours, font
  weight and scale, and a nudge for the docked block.

- **Reproducible builds.** `build.bat` needs only the Visual Studio Build Tools, produces the same
  bytes every time, and CI verifies that and attaches signed build provenance to every release.
