// The old HUD, drawn inside the page the current one runs in.
//
// It only listens. It reads the messages the interface is already receiving and draws its own
// nodes from them: it never posts a message, never calls back into the game and never makes a
// request. This file is one expression, a function the plugin calls with its settings.
(CFG) => {
  'use strict';

  const NS = '__gtawOldHud', ROOT = 'gtaw-oldhud-root', STYLE = 'gtaw-oldhud-style',
        HIDE = 'gtaw-oldhud-hide';

  // An earlier install may still be running in this world, or may have left its nodes behind in
  // one that is gone. Clear both before starting.
  if (window[NS]) { try { window[NS].destroy(); } catch (e) { /* it was already broken */ } }
  for (const id of [ROOT, STYLE, HIDE]) document.getElementById(id)?.remove();
  if (!document.body) return 'no-body';

  // ---- the old HUD's geometry ---------------------------------------------------------------
  // The game drew text at a point in screen fractions and at a text scale. x runs right from the
  // minimap's right edge and y runs up from its bottom edge; s is the scale.
  const DOCKED = {
    aviation: { x: 0.006, y: 0.205, s: 0.8 },
    speed:    { x: 0.006, y: 0.165, s: 0.8 },
    fuel:     { x: 0.006, y: 0.125, s: 0.8 },
    odometer: { x: 0.006, y: 0.085, s: 0.8 },
    left:     { x: 0.005, y: 0.045, s: 1.0 },
    compass:  { x: 0.024, y: 0.046, s: 1.0 },
    right:    { x: 0.038, y: 0.045, s: 1.0 },
    zone:     { x: 0.045, y: 0.040, s: 0.5 },
    street:   { x: 0.045, y: 0.016, s: 0.4 }
  };
  // These hang from the screen instead: x across it and y down it.
  const MONEY_X = 1 - 70 / 1920;
  const SCREEN = {
    cash:   { x: MONEY_X, y: 0.060, s: 0.8 },
    bank:   { x: MONEY_X, y: 0.100, s: 0.7 },
    admin:  { x: MONEY_X, y: 0.140, s: 0.5 },
    tester: { x: MONEY_X, y: 0.175, s: 0.5 },
    footer: { x: 0.5, y: 1 - 35 / 1080, s: 0.45 }
  };
  // The ELS state: this far above the minimap's bottom edge, but over with the balances, as two
  // lines of the game's text.
  const ELS_LIFT = 0.18, ELS_SCALE = 0.6, LINE_PER_SCALE = 0.07;

  // What a scale comes to on screen, as fractions of its height: how tall the capitals are, and
  // how far below the point the text was placed at its baseline falls. Fitted to screenshots of
  // the old HUD at 1280x720 and 1600x900, which agree to within a pixel on every line.
  const CAP = 0.0358, DROP = 0.0485, DROP_BASE = 0.0017;

  // How wide the outline is, as a fraction of the screen's height. How dark is in the stylesheet.
  const OUTLINE = 1.75 / 900;

  // Docked text starts this far right of its point.
  const INSET = 0.0008;

  // A long balance is pushed back in from the right until it clears the edge by this much.
  const EDGE = 13 / 1920;
  // The whole docked block moved right by this much while the big map was open.
  const BIGMAP_SHIFT = 0.089;
  // The lowest the docked block may hang from. The rectangle the game reports for the minimap can
  // run down to the edge of the screen, below where the minimap is drawn.
  const DOCK_FLOOR = 0.985;

  const ODO_MAX = 40000, KM_PER_MI = 1.60934, UNKNOWN = '\u2014';
  const V2 = CFG.style === '2.0';
  const DASH = V2 ? ' - ' : ' \u2013 ';

  // ---- state --------------------------------------------------------------------------------
  // null is "has not arrived yet" and is drawn as a dash, never as 0: an unknown balance and a
  // balance of zero must not look alike.
  const hud = { cash: null, bank: null, street: null, zone: null, propertyName: null,
                cardinal: null, version: null, players: null, time: null };
  const car = { visible: false, speed: null, kms: null, measure: false, fuel: null, maxFuel: 100,
                isPlane: false, altitude: null, heading: null, atcOnline: false,
                elsVisible: false, elsCode: 1 };
  const duty = { admin: false, support: false };
  let elsShownAt = 0, elsTimer = 0;
  let radarRaw = null, radar = null, bigmap = false, nudge = { x: 0, y: 0 };
  let hudVisible = true, paused = false, opaque = true, fadeMs = 200;

  // ---- nodes --------------------------------------------------------------------------------
  const element = (tag, cls, parent) => {
    const node = document.createElement(tag);
    if (cls) node.className = cls;
    if (parent) parent.appendChild(node);
    return node;
  };
  const sheet = (id, css) => {
    const node = element('style');
    node.id = id;
    node.textContent = css;
    return node;
  };
  const style = sheet(STYLE, CFG.css);
  const hide = sheet(HIDE, CFG.hideCss);
  const attachStyles = () => {
    for (const node of [style, hide])
      if (!node.isConnected) (document.head || document.documentElement).appendChild(node);
  };

  const root = element('div');
  root.id = ROOT;

  // Every write to the page goes through one of these two, which skip the ones that would change
  // nothing. Most messages change one number, and this is what makes them cost one text node and
  // its outline.
  const put = (text, value) => { if (text.data !== value) text.data = value; };
  const set = (node, property, value) => {
    const seen = node._set || (node._set = {});
    if (seen[property] !== value) { seen[property] = value; node.style[property] = value; }
  };

  // One drawn string, made of coloured parts. Each part is a text node. The outline is a second
  // copy of the whole string behind them, on a layer of its own, so that it is one even shade
  // however the copies it is made of overlap.
  const lines = {};
  const line = (name, group, cls, ...colours) => {
    const node = element('div', 'ohud-line ' + cls, root);
    const outline = element('span', 'ohud-outline', node).appendChild(document.createTextNode(''));
    const parts = colours.map((colour) =>
      element('span', colour && 'ohud-' + colour, node).appendChild(document.createTextNode('')));
    return (lines[name] = { node, outline, parts, group, on: null });
  };
  line('cash', 'cash', 'ohud-mid ohud-cash', '');
  line('bank', 'bank', 'ohud-mid ohud-bank', '');
  line('admin', 'staff', 'ohud-mid ohud-solid ohud-admin', '');
  line('tester', 'staff', 'ohud-mid ohud-solid ohud-tester', '');
  line('els', 'els', 'ohud-mid', '');
  line('elsState', 'els', 'ohud-mid', 'red', 'yellow', 'green');
  line('compass', 'location', 'ohud-mid', '');
  line('left', 'location', '', '');
  line('right', 'location', '', '');
  line('zone', 'location', '', '');
  line('street', 'location', '', '');
  line('speed', 'vehicle', '', '', 'blue');
  line('aviation', 'vehicle', '', '', 'blue', '', 'blue', '', 'green');
  line('fuel', 'vehicle', '', '', 'red', 'orange', 'green');
  line('odometer', 'vehicle', '', '');
  line('footer', 'footer', 'ohud-mid', '', 'yellow', '');

  const write = (name, ...texts) => {
    texts.forEach((t, i) => put(lines[name].parts[i], t));
    put(lines[name].outline, texts.join(''));
  };
  write('admin', 'Admin-Duty');
  write('tester', 'Tester-Duty');
  write('els', 'ELS');
  write('left', '|');
  write('right', '|');

  // ---- type ---------------------------------------------------------------------------------
  // The game sized text by how tall it came out, so this works backwards: it measures the face
  // the browser actually chose and finds the font size that draws capitals the right height.
  const ink = element('canvas').getContext('2d');
  ink.fontKerning = 'none';
  const REFERENCE = ['Brouge Avenue / Carson Avenue', '$189,256', '1.08 mi.', 'Davis'];
  let capRatio = 0.7, squeeze = 1, baselines = new Map();

  const useFont = (fonts) => { ink.font = CFG.fontWeight + ' 200px ' + fonts; };

  // The built-in face has the old HUD's own proportions, so it is what any other is fitted to.
  function calibrate() {
    const widths = (fonts) => {
      useFont(fonts);
      const cap = ink.measureText('H').actualBoundingBoxAscent;
      return { cap, of: REFERENCE.map((t) => ink.measureText(t).width / cap) };
    };
    const ours = widths(CFG.builtIn), theirs = widths(CFG.fonts);
    let fit = 0;
    for (let i = 0; i < REFERENCE.length; i++) fit += ours.of[i] / theirs.of[i] / REFERENCE.length;
    // Further out than this is not a face that squeezing is going to rescue.
    squeeze = fit > 0.35 && fit < 1.8 ? fit : 1;
    capRatio = theirs.cap > 0 ? theirs.cap / 200 : 0.7;
    baselines = new Map();
    set(root, 'fontWeight', CFG.fontWeight);
    root.style.setProperty('--ohud-sx', String(squeeze));
  }

  // How far a line's baseline is from its top. The browser rounds this in ways that move the text
  // by up to a pixel, so it is read off a real line, once per size.
  const ruler = element('div', 'ohud-line ohud-ruler', root);
  ruler.append('H', element('i'));
  function baselineAt(size) {
    let at = baselines.get(size);
    if (at === undefined) {
      ruler.style.fontSize = size + 'px';
      at = ruler.lastChild.getBoundingClientRect().bottom - ruler.getBoundingClientRect().top;
      baselines.set(size, at);
    }
    return at;
  }

  // ---- the layout editor (/hudlayout) -------------------------------------------------------
  // The editor is the page's own and the old HUD cannot be registered in it, but its session is
  // all on the page: a toolbar while it is open, a grid while snapping is on, its buttons in a
  // fixed order. So the old HUD's blocks are edited inside that session, the same way, and the
  // result is handed to the plugin through its heartbeat to keep.
  //
  // x and y are fractions of the screen and s multiplies the text scale.
  const GROUPS = ['cash', 'bank', 'staff', 'els', 'location', 'vehicle', 'footer'];
  const REST = { x: 0, y: 0, s: 1, hidden: false };
  const SCALE_STEP = 0.05, SCALE_MIN = 0.6, SCALE_MAX = 3, GRID = 10;
  const BUTTON_RESET = 2, BUTTON_CANCEL = 3;
  const editors = document.getElementsByClassName('hle-root');
  const grids = document.getElementsByClassName('hle-grid');

  const clamp = (v, low, high) => Math.min(high, Math.max(low, v));

  const parseLayout = (text) => {
    const out = {};
    for (const l of text.split('\n')) {
      const m = /^\s*([a-z]+)\s*=\s*(-?[\d.]+)\s+(-?[\d.]+)\s+([\d.]+)\s+([01])\s*$/.exec(l);
      if (!m || !GROUPS.includes(m[1])) continue;
      const [x, y, s] = [m[2], m[3], m[4]].map(Number);
      if (![x, y, s].every(Number.isFinite)) continue;
      out[m[1]] = { x: clamp(x, -1, 1), y: clamp(y, -1, 1), s: clamp(s, SCALE_MIN, SCALE_MAX),
                    hidden: m[5] === '1' };
    }
    return out;
  };
  const formatLayout = (l) => GROUPS
    .filter((g) => l[g] && (l[g].x || l[g].y || l[g].s !== 1 || l[g].hidden))
    .map((g) => `${g} = ${l[g].x.toFixed(5)} ${l[g].y.toFixed(5)} ${l[g].s.toFixed(2)} ` +
                (l[g].hidden ? '1' : '0'))
    .join('\n');

  let layout = parseLayout(CFG.layout), before = '', changed = null;
  let editing = false, cancelled = false, drag = null;

  const block = (group) => layout[group] || REST;
  const editable = (group) => layout[group] || (layout[group] = { ...REST });

  for (const group of GROUPS) {
    const first = Object.values(lines).find((l) => l.group === group);
    first.cross = element('span', 'ohud-x', first.node);
  }
  const groupOf = (target) =>
    Object.values(lines).find((l) => l.node.contains(target))?.group;

  // Opening the editor takes a copy to go back to. Closing it is a save unless Cancel was
  // pressed, because Save, Escape and the game's own close all keep what was done.
  function followEditor() {
    const open = editors.length > 0;
    if (open === editing) return;
    editing = open;
    if (open) {
      before = formatLayout(layout);
      cancelled = false;
    } else {
      endDrag();
      const now = formatLayout(layout);
      if (cancelled) layout = parseLayout(before);
      else if (now !== before) changed = now;
    }
    root.className = open ? 'ohud-editing' : '';
    relayout();
  }

  function onClick(event) {
    if (!editing) return;
    const button = event.target.closest?.('button');
    const bar = button?.closest('[class*="hle-buttons"]');
    if (!bar) return;
    const which = [...bar.children].filter((n) => n.tagName === 'BUTTON').indexOf(button);
    if (which === BUTTON_RESET) { layout = {}; relayout(); }
    if (which === BUTTON_CANCEL) cancelled = true;
  }

  function onMouseDown(event) {
    const group = editing && event.button === 0 && groupOf(event.target);
    if (!group) return;
    event.preventDefault();
    event.stopPropagation();
    const at = editable(group);
    if (event.target.className === 'ohud-x') {
      at.hidden = !at.hidden;
      relayout();
      return;
    }
    drag = { at, mouseX: event.clientX, mouseY: event.clientY, x: at.x, y: at.y };
    window.addEventListener('mousemove', onMouseMove);
    window.addEventListener('mouseup', endDrag);
  }

  function onMouseMove(event) {
    const snap = (px) => (grids.length > 0 ? Math.round(px / GRID) * GRID : px);
    const W = window.innerWidth, H = window.innerHeight;
    drag.at.x = clamp(snap(drag.x * W + event.clientX - drag.mouseX) / W, -1, 1);
    drag.at.y = clamp(snap(drag.y * H + event.clientY - drag.mouseY) / H, -1, 1);
    relayout();
  }

  function endDrag() {
    drag = null;
    window.removeEventListener('mousemove', onMouseMove);
    window.removeEventListener('mouseup', endDrag);
  }

  function onWheel(event) {
    const group = editing && groupOf(event.target);
    if (!group) return;
    event.preventDefault();
    event.stopPropagation();
    const at = editable(group), step = event.deltaY < 0 ? SCALE_STEP : -SCALE_STEP;
    at.s = clamp(Math.round((at.s + step) * 100) / 100, SCALE_MIN, SCALE_MAX);
    relayout();
  }

  // ---- the minimap --------------------------------------------------------------------------
  // The rectangle arrives in the game's own screen space. It is scaled to the window and then
  // given the same inset and aspect correction the minimap is drawn with, so the old HUD docks
  // against the edge that is actually on screen.
  function setRadar(r) {
    const ok = r && [r.left, r.top, r.width, r.height].every(Number.isFinite) &&
               r.width > 0 && r.height > 0;
    radarRaw = ok ? { ...r } : null;
    radar = ok ? scaleRadar(radarRaw) : null;
  }

  function scaleRadar(r) {
    const sx = r.screenW > 0 ? window.innerWidth / r.screenW : 1;
    const sy = r.screenH > 0 ? window.innerHeight / r.screenH : 1;
    const wide = r.screenW > 0 && r.screenH > 0 && r.screenW / r.screenH > 16 / 9 + 0.001;
    const width = r.width * sx, height = r.height * sy;
    const right = r.left * sx + width * (1 + (wide ? 0.042 : 0.029));
    // The drawn minimap keeps its own shape and sits at the bottom of the rectangle.
    const shifted = wide && width / 1.4185 < height ? 2 : 0;
    return { right, bottom: r.top * sy + height + shifted };
  }

  // What the layout editor writes on a widget it has moved or scaled.
  const TRANSFORM = /translate\(\s*(-?[\d.]+)px\s*,\s*-?[\d.]+px\s*\)\s*scale\(\s*([\d.]+)\s*\)/;

  // The corner the docked block is measured from: the minimap's right edge and its bottom.
  function anchor(W, H) {
    const floor = DOCK_FLOOR * H;
    if (radar) return { x: radar.right, y: Math.min(radar.bottom, floor) };

    // Until the first rectangle arrives, work back from the current HUD's compass. It sits at the
    // minimap's right edge plus max(10, 6% of its width) and is a fifth as wide. The player may
    // have moved or scaled it, so both are taken back out.
    const compass = document.querySelector('.compassW');
    const box = compass?.getBoundingClientRect();
    if (!box?.width) return { x: null, y: floor };
    const moved = TRANSFORM.exec(compass.style.transform);
    const width = box.width / (Number(moved?.[2]) || 1) * 5;
    return { x: box.left - (Number(moved?.[1]) || 0) - Math.max(10, width * 0.06), y: floor };
  }

  // ---- drawing ------------------------------------------------------------------------------
  // A message changes what the lines say; only a resize, a new minimap, a font or the editor
  // changes where they are. The two are kept apart so that a speed update, twenty times a second,
  // never recomputes a position or makes the browser lay the page out.
  let scheduled = false, moved = true, dock = { x: null, y: 0 };

  function schedule() {
    if (scheduled) return;
    scheduled = true;
    window.requestAnimationFrame(draw);
  }
  function relayout() { moved = true; schedule(); }

  function draw() {
    scheduled = false;
    if (moved) { moved = false; place(); }
    set(root, 'transitionDuration', fadeMs + 'ms');
    set(root, 'opacity', hudVisible && !paused && opaque ? '1' : '0');
    drawText();
    keepInside('cash');
    keepInside('bank');
  }

  function place() {
    const W = window.innerWidth, H = window.innerHeight;
    const at = (name, x, y, s) => {
      const l = lines[name], b = block(l.group);
      l.x = x + b.x * W;
      l.size = CAP * s * b.s * CFG.fontScale * H / capRatio;
      const baseline = y + b.y * H + (DROP * s * b.s + DROP_BASE) * H;
      set(l.node, 'fontSize', l.size + 'px');
      set(l.node, 'left', l.x + 'px');
      set(l.node, 'top', baseline - baselineAt(l.size) + 'px');
    };

    // The game surrounded every glyph with an outline. Eight copies of the text, one in each
    // direction, is that.
    const w = CFG.outlineWidth * OUTLINE * H;
    set(root, 'transform', nudge.x || nudge.y
      ? `translate(${nudge.x * 100}vw,${nudge.y * 100}vh)` : '');
    root.style.setProperty('--ohud-outline', w > 0
      ? [[-.75, -.75], [0, -1], [.75, -.75], [-1, 0], [1, 0], [-.75, .75], [0, 1], [.75, .75]]
          .map(([x, y]) => `${x * w}px ${y * w}px 0 var(--ohud-edge)`).join(',')
      : 'none');

    for (const name in SCREEN) at(name, SCREEN[name].x * W, SCREEN[name].y * H, SCREEN[name].s);

    dock = anchor(W, H);
    const elsY = dock.y - ELS_LIFT * H;
    at('els', MONEY_X * W, elsY, ELS_SCALE);
    at('elsState', MONEY_X * W, elsY + LINE_PER_SCALE * ELS_SCALE * block('els').s * H, ELS_SCALE);

    if (dock.x !== null) {
      const x = dock.x + ((bigmap ? BIGMAP_SHIFT : 0) + CFG.dockX) * W;
      const y = dock.y + CFG.dockY * H;
      for (const name in DOCKED)
        at(name, x + (DOCKED[name].x + INSET) * W, y - DOCKED[name].y * H, DOCKED[name].s);
    }
    useFont(CFG.fonts);
  }

  // The balances are centred on one point, so a long one runs towards the edge of the screen.
  function keepInside(name) {
    const l = lines[name], W = window.innerWidth;
    const width = ink.measureText(l.parts[0].data).width / 200 * l.size * squeeze;
    const over = l.x + width / 2 - (1 - EDGE) * W;
    set(l.node, 'left', (over > 0 && !block(name).x ? l.x - over : l.x) + 'px');
  }

  const show = (name, on) => {
    const l = lines[name], hidden = block(l.group).hidden;
    // A block hidden in the editor is drawn faded while it is open, so it can be brought back.
    set(l.node, 'display', on && (!hidden || editing) ? '' : 'none');
    if (l.faded !== hidden) l.node.classList.toggle('ohud-faded', (l.faded = hidden));
  };

  const number = (v) => {
    if (typeof v === 'string') v = v.replace(/[^\d.-]/g, '') || NaN;
    else if (typeof v !== 'number') return null;
    return Number.isFinite(Number(v)) ? Number(v) : null;
  };
  const text = (v) => (typeof v === 'string' ? v.trim() : Number.isFinite(v) ? String(v) : '');
  const whole = (n) => (n === null ? UNKNOWN : String(Math.round(n)));
  const money = (v) => {
    const n = number(v);
    return n === null ? UNKNOWN : '$' + String(Math.round(n)).replace(/\B(?=(\d{3})+$)/g, ',');
  };

  // While the editor is open every block is drawn, up at the time or not, so it can be placed.
  function drawText() {
    write('cash', money(hud.cash));
    write('bank', money(hud.bank));
    show('cash', CFG.showCash);
    show('bank', CFG.showBank);
    show('admin', CFG.showStaff && (duty.admin || editing));
    show('tester', CFG.showStaff && (duty.support || editing));

    const code = number(car.elsCode);
    write('elsState', code === 2 || code === 3 ? '' : 'OFF', code === 2 ? 'LIGHTS' : '',
          code === 3 ? 'SIREN' : '');
    const els = editing || (CFG.showEls && car.visible && !!car.elsVisible &&
                            (CFG.elsHoldMs <= 0 || Date.now() - elsShownAt < CFG.elsHoldMs));
    show('els', els);
    show('elsState', els);

    const version = text(hud.version).replace(/^v/i, ''), players = number(hud.players),
          time = text(hud.time);
    write('footer', CFG.serverName + DASH, CFG.gamemodeName + (version && ' v' + version),
          (CFG.showPlayers && players !== null
            ? DASH + Math.round(players) + '/' + CFG.maxPlayers : '') +
          (CFG.showTime && !V2 && time ? DASH + time : ''));
    show('footer', CFG.showFooter);

    const docked = dock.x !== null;
    drawLocation(docked && CFG.showLocation);
    drawVehicle(docked && (car.visible || editing));
  }

  // A property's name takes the place of the whole block, on the street's line.
  function drawLocation(on) {
    const property = text(hud.propertyName), zone = text(hud.zone), street = text(hud.street),
          compass = text(hud.cardinal);
    write('compass', compass);
    write('zone', zone);
    write('street', property || street);
    show('compass', on && !property && !!compass);
    show('right', on && !property && !!compass);
    show('left', on && !property && !!compass && V2 && car.visible);
    show('zone', on && !property && !!zone);
    show('street', on && !!(property || street));
  }

  function drawVehicle(on) {
    // speed arrives in whichever unit measure names. kms arrives in miles, despite its name.
    const inMetric = !!car.measure;
    const metric = CFG.units === 'metric' || (CFG.units === 'auto' && inMetric);
    let speed = number(car.speed), odometer = number(car.kms);
    if (speed !== null && metric !== inMetric)
      speed = metric ? speed * KM_PER_MI : speed / KM_PER_MI;
    write('speed', metric ? 'KMH ' : 'MPH ', whole(speed));

    // Rounded first and compared second, so a reading that rounds to 0.00 is not drawn.
    if (odometer !== null)
      odometer = Math.round((metric ? odometer * KM_PER_MI : odometer) * 100) / 100;
    write('odometer', (odometer === null ? UNKNOWN : odometer.toFixed(2)) +
                      (metric ? ' km.' : ' mi.'));

    const fuel = number(car.fuel), tank = number(car.maxFuel);
    const percent = fuel === null || !(tank > 0) ? null : clamp(fuel / tank * 100, 0, 100);
    drawFuel(percent ?? 0);

    const altitude = number(car.altitude);
    let heading = number(car.heading);
    if (heading !== null) heading = ((Math.round(heading) % 360) + 360) % 360;
    write('aviation', 'ALT: ', whole(altitude), ' ft. / HDG: ', whole(heading),
          car.atcOnline ? ' / ATC: ' : '', car.atcOnline ? 'ONLINE' : '');

    show('speed', on && CFG.showSpeed);
    show('fuel', on && CFG.showFuel && (percent !== null || editing));
    show('odometer', on && CFG.showOdometer &&
                     (editing || (odometer !== null && odometer > 0 && odometer < ODO_MAX)));
    show('aviation', on && CFG.showAviation && (!!car.isPlane || editing));
  }

  // Red for the first fifth of the tank, orange up to half, green above: as ten bars, one gone
  // for every ten percent, or as a percentage in the one colour.
  function drawFuel(percent) {
    const bars = Math.ceil(percent / 10), label = CFG.fuelLabel + ' ';
    if (V2) {
      const value = Math.round(percent) + '%';
      write('fuel', label, bars <= 2 ? value : '', bars > 2 && bars <= 5 ? value : '',
            bars > 5 ? value : '');
    } else {
      write('fuel', label, bars ? '|'.repeat(Math.min(2, bars)) : 'EMPTY',
            '|'.repeat(clamp(bars - 2, 0, 3)), '|'.repeat(Math.max(0, bars - 5)));
    }
  }

  // ---- messages -----------------------------------------------------------------------------
  // Merged, never replaced: an update carries only the fields that changed.
  const merge = (target, data) => {
    if (!data || typeof data !== 'object') return;
    for (const key in target) if (Object.hasOwn(data, key)) target[key] = data[key];
  };

  // The old HUD put the ELS state up for a few seconds after it changed and took it away again.
  const watchEls = (apply) => {
    const state = () => car.elsCode + '/' + !!car.elsVisible;
    const was = state();
    apply();
    if (was === state()) return;
    elsShownAt = Date.now();
    clearTimeout(elsTimer);
    if (CFG.elsHoldMs > 0 && car.elsVisible) elsTimer = setTimeout(schedule, CFG.elsHoldMs + 50);
  };

  const HANDLERS = {
    'HUD::SET_STATE': (d) => merge(hud, d),
    'NUI::Speedometer::State': (d) => watchEls(() => merge(car, d)),
    // Getting in starts from a clean reading: the last vehicle's does not carry over.
    'NUI::Speedometer::Show': (d) => watchEls(() => {
      Object.assign(car, { visible: true, speed: 0, altitude: 0, heading: 0,
                           elsVisible: false, elsCode: 1 });
      merge(car, d);
    }),
    'NUI::Speedometer::Hide': () => { car.visible = false; },
    'NUI::Hud::ToggleTip': (d) => { if (d && Object.hasOwn(duty, d.tip)) duty[d.tip] = !!d.visible; },
    'NUI::Hud::RadarRect': (d) => { setRadar(d); moved = true; },
    'NUI::Hud::ToggleBigmap': (d) => { bigmap = !!d?.active; moved = true; },
    'NUI::Hud::Offset': (d) => {
      nudge = { x: Number(d?.x) || 0, y: Number(d?.y) || 0 };
      moved = true;
    },
    'NUI::HudLayout::Edit': () => followEditor(),
    'SET_HUD_VISIBLE': (d) => { hudVisible = !!d; },
    'NUI::Hud::PauseMenu': (d) => { paused = !!d?.active; },
    'NUI::Hud::InactiveFade': (d) => {
      opaque = d?.opaque !== false;
      fadeMs = Number(d?.ms) > 0 && Number.isFinite(Number(d.ms)) ? Number(d.ms) : 200;
    }
  };

  function handle(message) {
    // A batch's children are also delivered one by one. Everything above lands on the same state
    // when it is applied twice, so that does no harm.
    if (message.action === 'NUI::Global::Batch') {
      if (Array.isArray(message.data))
        for (const child of message.data)
          if (child && child.action !== message.action) handle(child);
      return;
    }
    if (!Object.hasOwn(HANDLERS, message.action)) return;
    HANDLERS[message.action](message.data);
    schedule();
  }

  function onMessage(event) {
    let message = event.data;
    if (typeof message === 'string') {
      try { message = JSON.parse(message); } catch (e) { return; }
    }
    if (message && typeof message === 'object' && message.action) handle(message);
  }

  // ---- what was already on screen -----------------------------------------------------------
  // The plugin attaches partway through a session, and the next update for a field can be a long
  // way off. The current HUD's widgets are transparent, not gone, so what they say covers the
  // gap. The compass letter is left out because it is localised, and the mileage because its text
  // is in whichever unit that HUD is set to.
  function readScreen() {
    const read = (...selectors) => {
      for (const s of selectors) {
        const found = document.querySelector(s)?.textContent.trim();
        if (found) return found;
      }
      return null;
    };
    // Written in the client's own locale, so what is between the digits could be anything. A
    // balance is whole dollars, so the digits are all that is read.
    const balance = (selector) => {
      const shown = read(selector), digits = shown?.replace(/\D/g, '');
      if (!digits) return null;
      return /^\$?\s*-/.test(shown) ? -Number(digits) : Number(digits);
    };
    hud.cash ??= balance('.rightBlockSlot--cash .trVal');
    hud.bank ??= balance('.rightBlockSlot--bank .trVal');
    hud.zone ??= read('.locZoneInner', '.locZone');
    hud.street ??= read('.locStreet');
    hud.version ??= read('.brandVersion');
    hud.players ??= number(read('.brandPlayers'));
    hud.time ??= read('.wxTime', '.locMetaTime');
  }

  // ---- lifetime -----------------------------------------------------------------------------
  const recalibrate = () => { calibrate(); relayout(); };
  const onResize = () => { if (radarRaw) radar = scaleRadar(radarRaw); relayout(); };

  // The editor's toolbar comes and goes on the page. Looking for it is a cached lookup, and
  // nothing this script writes while drawing adds or removes a node.
  const observer = new MutationObserver(followEditor);

  attachStyles();
  document.body.appendChild(root);
  readScreen();
  root.addEventListener('mousedown', onMouseDown);
  root.addEventListener('wheel', onWheel, { passive: false });
  document.addEventListener('click', onClick, true);
  window.addEventListener('message', onMessage);
  window.addEventListener('resize', onResize);
  observer.observe(document.documentElement, { subtree: true, childList: true });
  followEditor();
  calibrate();
  draw();

  // The fonts are in the stylesheet, so nothing is fetched, but they are still decoded in the
  // background and the first measurement can beat them to it. Measure again once they are in.
  for (const fonts of [CFG.fonts, CFG.builtIn])
    document.fonts.load(CFG.fontWeight + ' 40px ' + fonts, 'H$1').then(recalibrate, () => {});

  window[NS] = {
    // The heartbeat. It also repairs: if something cleared the page's nodes, it puts them back.
    alive() {
      if (!document.body) return false;
      attachStyles();
      if (!root.isConnected) {
        document.body.appendChild(root);
        readScreen();
        relayout();
      }
      return true;
    },
    // The layout as the editor left it since the last call, or null when it has not changed.
    pull() {
      const text = changed;
      changed = null;
      return text;
    },
    destroy() {
      window.removeEventListener('message', onMessage);
      window.removeEventListener('resize', onResize);
      document.removeEventListener('click', onClick, true);
      endDrag();
      observer.disconnect();
      clearTimeout(elsTimer);
      for (const node of [root, style, hide]) node.remove();
      delete window[NS];
    }
  };
  return 'installed ' + CFG.version;
}
