// "Sweater": the page as if knitted. A theme that ships inside Morph
// (docs/design/themes.md). An agent, a page or a kept file can only name it.
// Runs in Morph's isolated world and is started and stopped by lens.js.
//
// The parts people read are cut out as pieces of fleece and sewn onto a deep,
// chunky knit. Surfaces with a colour of their own keep it, dyed as wool.
// Headings are drawn in yarn over their real text, and photos are knitted in.
// Each element gets a few marks (data-morph-yarn), and the look is all in the
// sheets here, so taking the sheets and marks away gives back the original.
(state, assets, yarn) => {
  const MARK = 'data-morph-yarn';
  // Private fields and other sites' frames are left exactly as they are: no
  // mark, and no rule below touches a field without one. The same fields that
  // snapshots and pictures withhold (is_secret in crates/bridge/src/browser.rs).
  const secret = (el) => {
    if (!el.matches('input, textarea')) return false;
    if (el.type === 'password' || /(^|\s)(cc-\S*|one-time-code|\S*-password)(\s|$)/i.test(el.getAttribute('autocomplete') ?? '')) return true;
    return ['name', 'id'].some((a) => {
      const raw = el.getAttribute(a) ?? '', n = raw.toLowerCase();
      const words = raw.replace(/([a-z0-9])(?=[A-Z])|([A-Z])(?=[A-Z][a-z])/g, '$1$2 ').toLowerCase().split(/[^a-z0-9]/);
      return words.some((w) => /^(otp|pin|csc|ssn)$/.test(w)) || /passw|passcode|passphrase|pwd|cvv|cvc/.test(n)
        || /cardnum|ccnum|onetime|securitycode|verificationcode|socialsecurity|otpcode/.test(n.replace(/[-_]/g, ''));
    });
  };
  const now = () => performance.now();

  // ---- Colour ----
  let paint;
  const seen = new Map();
  const rgba = (c) => {
    let v = seen.get(c);
    if (v) return v;
    if (seen.size > 5000) seen.clear();
    const m = /^rgba?\((\d+), (\d+), (\d+)(?:, ([\d.]+))?\)$/.exec(c);
    if (m) v = [+m[1], +m[2], +m[3], m[4] === undefined ? 1 : +m[4]];
    else {
      paint ??= new OffscreenCanvas(1, 1).getContext('2d', { willReadFrequently: true });
      paint.clearRect(0, 0, 1, 1); paint.fillStyle = '#000'; paint.fillStyle = c; paint.fillRect(0, 0, 1, 1);
      const d = paint.getImageData(0, 0, 1, 1).data;
      v = [d[0], d[1], d[2], d[3] / 255];
    }
    seen.set(c, v);
    return v;
  };
  const lin = (v) => { v /= 255; return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; };
  const unlin = (v) => Math.round(255 * Math.min(1, Math.max(0, v <= 0.0031308 ? v * 12.92 : 1.055 * v ** (1 / 2.4) - 0.055)));
  const toLch = ([r, g, b]) => {
    [r, g, b] = [lin(r), lin(g), lin(b)];
    const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b), m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b), s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
    const A = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s, B = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
    return [0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s, Math.hypot(A, B), Math.atan2(B, A)];
  };
  const toRgb = ([L, C, h]) => {
    const A = C * Math.cos(h), B = C * Math.sin(h);
    const l = (L + 0.3963377774 * A + 0.2158037573 * B) ** 3, m = (L - 0.1055613458 * A - 0.0638541728 * B) ** 3, s = (L - 0.0894841775 * A - 1.291485548 * B) ** 3;
    return [unlin(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s), unlin(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s), unlin(-0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s)];
  };
  const lum = (c) => 0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2]);
  const ratio = (a, b) => { const [x, y] = [lum(a), lum(b)]; return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05); };
  const mix = (top, under, a) => top.slice(0, 3).map((v, i) => Math.round(v * a + under[i] * (1 - a)));
  const css = (c) => `rgb(${c.slice(0, 3).join(' ')})`;
  const WARM = 80 * Math.PI / 180, NIGHT = 275 * Math.PI / 180;

  // The wool for a colour. Greys become cream or charcoal, colours calm down.
  const wool = (c) => {
    const [L, C, h] = toLch(c);
    // A hint of colour in a grey becomes a pastel, so panels stand out.
    const own = C > 0.004;
    if (C < 0.03) return toRgb(L > 0.5 ? [0.80 + (L - 0.5) * 0.36, own ? 0.035 : L > 0.99 ? 0.022 : 0.034, own ? h : WARM] : [0.22 + L * 0.4, 0.028, own ? h : NIGHT]);
    return toRgb([Math.min(0.965, Math.max(0.28, L)), Math.min(C, L > 0.85 ? 0.06 : 0.125), h]);
  };
  // How much a tile darkens and lightens the colour under it, at its worst
  // for text (printed by lab/fabric/tiles.mjs).
  const TILE = { chunky: [0.4, 0.16], fine: [0.1, 0.07], rib: [0.36, 0.17], btn: [0.12, 0.1], none: [0, 0] };
  const shaded = (c, tile, lighter) => (lighter ? mix([255, 250, 240], c, TILE[tile][1]) : mix([38, 22, 14], c, TILE[tile][0]));
  const CREAM = [255, 252, 245], BARK = [30, 18, 12];
  // Wool that text of that kind (lighter or darker than it) can be read on.
  // Light text on a coarse knit gets some to spare, for what's faded there.
  const carry = (c, tile, lighter) => {
    let [L, C, h] = toLch(c), out = c;
    const least = lighter && (tile === 'chunky' || tile === 'rib') ? 6 : 4.75;
    for (let i = 0; i < 40 && ratio(lighter ? CREAM : BARK, shaded(out, tile, lighter)) < least; i++) { L += lighter ? -0.015 : 0.015; C *= 0.997; out = toRgb([L, C, h]); }
    return out;
  };
  // Thread for text: the same hue, readable on that wool. It stays lighter
  // or darker than what's behind it, as it was. `faded` is how see-through the
  // site makes the text, [on its surface, together with its surface, over what].
  const reading = (on, tile, lighter, faded) => {
    const bg = shaded(on, tile, lighter);
    if (!faded) return (v) => ratio(v, bg);
    const [a, b, under] = faded;
    return (v) => ratio(mix(mix(v, bg, a), under, b), mix(bg, under, b));
  };
  const ink = (c, on, tile = 'none', lighter = lum(c) > lum(on), least = 4.6, faded = null) => {
    const reads = reading(on, tile, lighter, faded);
    let [L, C, h] = toLch(c);
    if (C < 0.03) [C, h] = lighter ? [0.025, WARM] : [0.03, 0.9]; else C = Math.min(C, 0.14);
    L = lighter ? Math.min(0.95, L) : Math.max(0.27, L);
    let out = toRgb([L, C, h]);
    for (let i = 0; i < 45 && reads(out) < least; i++) { L += lighter ? 0.02 : -0.02; if (L < 0 || L > 1) break; out = toRgb([L, C, h]); }
    if (reads(out) >= least) return out;
    return ratio(CREAM, shaded(on, tile, true)) > ratio(BARK, shaded(on, tile, false)) ? CREAM : BARK;
  };

  // ---- Sheets ----
  const url = (name) => `url("data:image/webp;base64,${assets[name]}")`;
  const Y = (t) => `[${MARK}~="${t}"]`;
  const fixed = new CSSStyleSheet(), dyed = new CSSStyleSheet();
  dyed.replaceSync('@layer morph-theme {}');
  fixed.replaceSync(`@layer morph-theme {
    :root { --mk: ${url('knit')}; --mf: ${url('fine')}; --mr: ${url('rib')};
      scrollbar-color: #9b2f36 #e6d8c0 !important; }
    :host { --mk: ${url('knit')}; --mf: ${url('fine')}; --mr: ${url('rib')}; }
    :root, :host { --mks: 302.5px; --mfs: 160px; --mrs: 77.5px; --mbl: hard-light }
    ${Y('chunky')} { background-image: var(--mk) !important; background-size: var(--mks) !important; background-repeat: repeat !important; background-position: 0 0 !important; background-blend-mode: var(--mbl) !important }
    ${Y('fine')} { background-image: var(--mf) !important; background-size: var(--mfs) !important; background-repeat: repeat !important; background-position: 0 0 !important; background-blend-mode: var(--mbl) !important }
    ${Y('rib')} { background-image: var(--mr) !important; background-size: var(--mrs) !important; background-repeat: repeat !important; background-position: 0 0 !important; background-blend-mode: var(--mbl) !important }
    ${Y('btn')} { background-image: var(--mf) !important; background-size: var(--mfs) !important; background-repeat: repeat !important; background-blend-mode: var(--mbl) !important; border-radius: max(8px, var(--mrad, 0px)) !important;
      box-shadow: inset 0 1px 1px rgb(255 250 240 / .45), inset 0 -2px 3px rgb(38 22 14 / .28), 0 0 4px 1px var(--mw), 0 2px 5px 1px rgb(38 22 14 / .4) !important; text-shadow: none !important }
    ${Y('sewn')}:not(:focus-visible) { outline: 1.5px dashed color-mix(in srgb, currentColor 65%, transparent) !important; outline-offset: -4px !important }
    ${Y('btn')}:hover { filter: brightness(1.08) !important }
    ${Y('btn')}:active { transform: translateY(1px) }
    ${Y('fuzz')} { box-shadow: 0 0 5px 2px var(--mw), 0 3px 9px 1px rgb(38 22 14 / .28) !important }
    ${Y('patch')} { outline: 2px dashed var(--mthread, #9b2f36) !important; outline-offset: -5px !important }
    ${Y('bt')} { border-top-style: dashed !important } ${Y('br')} { border-right-style: dashed !important }
    ${Y('bb')} { border-bottom-style: dashed !important } ${Y('bl')} { border-left-style: dashed !important }
    ${Y('cream')} { color: ${css(CREAM)} !important; -webkit-text-fill-color: currentcolor !important }
    ${Y('bark')} { color: ${css(BARK)} !important; -webkit-text-fill-color: currentcolor !important }
    ${Y('solid')} { opacity: 1 !important }
    ${Y('clear')} { background: none !important; box-shadow: none !important }
    ${Y('piece')} { box-shadow: none !important; border-radius: 10px !important }
    ${Y('collar')} { box-shadow: 0 6px 10px -3px rgb(20 12 8 / .55), inset 0 -4px 6px -4px rgb(20 12 8 / .5) !important }
    ${Y('pic')}:not(:hover) { filter: var(--mpic) !important }
    ${Y('pics')}:not(:hover) { filter: var(--mpics) !important }
    ${['', '::before', '::after'].map((p) => Y('still') + p).join(', ')} { transition-duration: 0s !important; transition-delay: 0s !important }
    a { text-decoration-style: dashed !important; text-decoration-thickness: 1.5px }
    :is(input[${MARK}], progress) { accent-color: #9b2f36 }
    :is(a, button, summary, select, :is(input, textarea)[${MARK}], :is([tabindex]:not([tabindex="-1"]), [contenteditable]):not(input, textarea, iframe, object, embed)):focus-visible { outline: 3px solid #1d5fc4 !important; outline-offset: 2px !important; box-shadow: 0 0 0 2px #fff8ea, 0 0 0 6px #fff8ea !important }
  }`);
  // On while the theme reads and writes: a colour that fades would read as the
  // one before. Only the length is changed, so what a site has already set
  // moving carries on.
  const still = new CSSStyleSheet();
  still.replaceSync('@layer morph-theme { *, *::before, *::after { transition-duration: 0s !important; transition-delay: 0s !important } }');
  still.disabled = true;
  const layer = dyed.cssRules[0];
  const [KNIT] = [fixed.cssRules[0].cssRules[0].style];
  const tokens = new Map();
  // A page that never runs out of new colours can't grow the sheet forever:
  // past this, an element that needs a new one keeps the site's own look. Every
  // rule slows every element down; busy real pages need 40 to 330.
  const FULL = 1000;
  let refused = false;
  const token = (kind, value, body, part = '') => {
    const key = kind + value;
    let t = tokens.get(key);
    if (!t) {
      if (tokens.size >= FULL) { refused = true; return null; }
      t = `${kind}${tokens.size}`;
      tokens.set(key, t);
      layer.insertRule(`${Y(t)}${part} { ${body} }`, layer.cssRules.length);
    }
    return t;
  };

  // ---- Cutting the page into pieces ----
  // What people read is sewn onto the knit, so nobody reads on the coarse part.
  // parts: element -> 'clear' (only holds pieces: see-through), 'collar' (a bar
  // across the page), or { out } (a piece, and how far its edge reaches past it).
  let parts = new Map(), ground = null, paper = null, thread = null, below = 0, uncut = '';
  const cut = () => {
    // Read as the site has it, not in the wool it may have on by now.
    still.disabled = false; fixed.disabled = dyed.disabled = true;
    try { measure(); } finally { fixed.disabled = dyed.disabled = false; draw(); still.disabled = true; }
  };
  const measure = () => {
    parts = new Map(); ground = null; below = 0; hue = siteHue();
    const body = document.body, W = innerWidth, page = body && rgba(getComputedStyle(body).backgroundColor), under = rgba(getComputedStyle(document.documentElement).backgroundColor);
    if (!body || W < 700) return;
    const base = page[3] >= 0.5 ? page : under[3] >= 0.5 ? under : canvasColor(), dark_ = lum(base) < 0.18;
    if (ratio(base, dark_ ? [0, 0, 0] : [255, 255, 255]) > 1.6 || getComputedStyle(body).backgroundImage !== 'none' || getComputedStyle(document.documentElement).backgroundImage !== 'none') return;
    const found = new Map(), solid = [], pieces = [];
    let steps = 0, plain_ = true, panel = false;
    const HOLDS = 'img, svg, video, canvas, input, button, select, textarea, iframe, object, embed';
    const piece = (el, r, s) => { if (el.matches(HOLDS) || el.textContent.trim() || el.querySelector(HOLDS)) pieces.push([el, r, s]); };
    const walk = (el, deep) => {
      if (!plain_) return;
      if (++steps > 1500 || deep > 30) { plain_ = false; return; }
      if (el.matches(SKIP)) return;
      const s = getComputedStyle(el), r = el.getBoundingClientRect();
      if (s.display === 'none' || s.visibility === 'hidden') return;
      const bg = rgba(s.backgroundColor), own = (bg[3] >= 0.5 && ratio(bg, base) > (r.width > W * 0.93 ? 1.12 : 1.03)) || s.backgroundImage !== 'none';
      const kids = [...el.children].filter((k) => !k.matches(SKIP));
      if (r.width < 2 || r.height < 2) { for (const k of kids) walk(k, deep + 1); return; }
      // Kept for screen readers only, or off the side.
      if ((r.width < 20 && r.height < 20 && s.overflow !== 'visible') || r.right < 0 || r.left > W || r.bottom + scrollY < 0) return;
      if (own) { solid.push(r); if (r.width < W * 0.95 && r.height > 300) panel = true; return; }
      if (s.position === 'fixed' || s.position === 'sticky' && r.width > W * 0.9 && r.height < 200) { if (r.width > W * 0.9 && r.height < 200) { found.set(el, 'collar'); solid.push(r); } else piece(el, r, s); return; }
      if (r.width > W * 0.9 && r.height > 24 && r.height < 200 && (el.matches(EDGE) || r.top + scrollY < 40) && !el.contains(document.querySelector('main, article'))) { found.set(el, 'collar'); solid.push(r); return; }
      const leaf = !kids.length || ownText(el) || el.matches('img, svg, video, canvas, picture, table, ul, ol, dl, p, h1, h2, h3, h4, form, button, a, input, iframe, object, embed');
      const shown = kids.map((k) => k.getBoundingClientRect()).filter((b) => b.width > 40 && b.height > 40);
      const columns = !leaf && r.height > 300 && shown.length > 1 && shown.some((a) => shown.some((b) => b.left - a.right >= 14 && Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > 100));
      // Down to the part that really holds things, but not past one that cuts
      // off what reaches out of it, as the sewn edge does.
      const wrapper = !leaf && kids.length === 1 && s.overflow === 'visible';
      if (!leaf && (r.width > W * 0.93 || columns || wrapper)) {
        const had = pieces.length, held = solid.length;
        found.set(el, 'clear');
        for (const k of kids) walk(k, deep + 1);
        // A crowd of little ones reads better as one piece.
        if (columns && pieces.length - had > 10 && solid.length === held && r.width < W * 0.93) { pieces.length = had; pieces.push([el, r, s]); for (const k of found.keys()) if (el.contains(k)) found.delete(k); }
        return;
      }
      piece(el, r, s);
    };
    walk(body, 0);
    const big = pieces.filter(([, r]) => r.height > 160 && r.width > 200);
    const across = pieces.find(([, r]) => r.width > W * 0.95 && r.height > Math.max(400, body.scrollHeight * 0.3));
    uncut = !plain_ ? 'too deep' : pieces.length > 90 ? `${pieces.length} pieces` : !(big.length || panel) ? 'nothing big' : across ? `all across: ${across[0].localName}.${across[0].className}` : '';
    if (uncut) return;
    // How far each edge may reach before it meets something else. Two pieces
    // that stand right on top of each other are one, with no edge between them,
    // and a side with no room for an edge is tucked under.
    const boxes = [...solid.map((r) => [r, true]), ...pieces.map((p) => [p[1], false])];
    for (const [el, r, s] of pieces) {
      const out = [r.top + scrollY, W - r.right, 60, r.left].map((v) => (v < 3 ? 22 : v - 1)), joined = [false, false, false, false];
      for (const [o, hard] of boxes) {
        if (o === r) continue;
        const x = Math.min(r.right, o.right) - Math.max(r.left, o.left), y = Math.min(r.bottom, o.bottom) - Math.max(r.top, o.top);
        const same = !hard && Math.abs(o.left - r.left) < 6 && Math.abs(o.right - r.right) < 6;
        const meet = (side, gap) => { if (same && gap < 14 && side % 2 === 0) { joined[side] = true; out[side] = gap / 2; } else if (!joined[side]) out[side] = Math.min(out[side], Math.max(0, hard ? gap - 2 : gap / 2 - 1)); };
        if (x > 0) { if (o.bottom <= r.top + 1) meet(0, r.top - o.bottom); if (o.top >= r.bottom - 1) meet(2, o.top - r.bottom); }
        if (y > 0) { if (o.right <= r.left + 1) meet(3, r.left - o.right); if (o.left >= r.right - 1) meet(1, o.left - r.right); }
      }
      const room = out.map((v, i) => Math.min(v, 22) + (parseFloat(s[`padding${['Top', 'Right', 'Bottom', 'Left'][i]}`]) || 0));
      const thick = r.width > 120 && r.height > 60 && [1, 3].every((i) => room[i] >= 14 || room[i] < 4) && (room[1] >= 14 || room[3] >= 14), wide = thick ? 26 : 17;
      found.set(el, { thick, out: out.map((v, i) => (joined[i] ? Math.ceil(v) : Math.max(0, Math.floor(Math.min(v, thick ? 22 : 12))))), width: room.map((v, i) => (joined[i] || v < (i % 2 ? 4 : 3) ? 0 : wide)) });
    }
    parts = found; paper = base.slice(0, 3);
    const h = hue;
    ground = toRgb(dark_ ? [0.23, 0.035, h] : [0.385, 0.075, h]);
    // Berry or mustard, whichever is further from the ground's own hue.
    const far = (a) => Math.abs(Math.atan2(Math.sin(a - h), Math.cos(a - h)));
    thread = far(0.45) > far(1.4) || far(0.45) > 1.1 ? [0.53, 0.155, 0.45] : [0.74, 0.125, 1.4];
    if (making) draw_(-1, () => yarn.needle(ground), (url) => KNIT.setProperty('--mneedle', url));
    below = Math.min(...pieces.map(([, r]) => r.top), ...solid.filter((r) => r.top > 60).map((r) => r.top));
  };

  // ---- Drawing in yarn ----
  // One thing at a time and a few milliseconds at a time, nearest first. A
  // drawing's rule goes in only once its picture has really loaded, so where
  // a site refuses them, its own text and edges stay.
  const S = 2, jobs = [], made = new Map();
  let drawing = false;
  const breath = () => new Promise((r) => { const c = new MessageChannel(); c.port1.onmessage = () => { c.port1.close(); r(); }; c.port2.postMessage(0); });
  const work = async () => {
    if (drawing) return;
    drawing = true;
    try {
      while (jobs.length && !stopped && !fixed.plain) {
        jobs.sort((a, b) => a.when - b.when);
        const { draw: begin, use } = jobs.shift();
        await breath();
        const it = begin();
        let step = { done: !it };
        while (!step.done) {
          const until = now() + 8;
          do step = it.next(); while (!step.done && now() < until);
          if (!step.done) { await breath(); if (stopped) return; }
        }
        if (!step.value) continue;
        const blob = await step.value.convertToBlob({ type: 'image/webp', quality: 0.88 });
        const data = await new Promise((ok, no) => { const f = new FileReader(); f.onload = () => ok(f.result); f.onerror = no; f.readAsDataURL(blob); });
        const probe = new Image();
        probe.src = data;
        try { await probe.decode(); } catch { continue; }
        if (!stopped) use(`url("${data}")`);
      }
    } catch { /* what isn't drawn keeps the look it has */ } finally { drawing = false; if (jobs.length && !stopped && !fixed.plain) work(); }
  };
  const draw_ = (when, begin, use) => { if (!fixed.plain) { jobs.push({ when, draw: begin, use }); work(); } };
  const rule = (text) => { layer.insertRule(text, layer.cssRules.length); return layer.cssRules[layer.cssRules.length - 1]; };
  const once = (key, body) => { if (made.has(key)) return made.get(key); if (made.size > 40) return null; const t = `e${made.size}`; made.set(key, t); body(t); return t; };

  // A piece's edge: one small picture, stretched round it as a border that
  // reaches outwards, so nothing on the page moves.
  const sew = (part, color) => {
    const px = (l) => l.map((v) => `${v}px`).join(' '), thick = part.thick, c = toRgb(thread);
    if (!part.width.some(Boolean)) return [];
    // An empty picture holds the edge's place until it's drawn: without one, the
    // browser may not repaint what's outside the box when the edge arrives.
    const marks = [token('o', part.out.join() + part.width.join(), `border-image-source: linear-gradient(transparent, transparent) !important; border-image-slice: 0 !important; border-image-outset: ${px(part.out)} !important; border-image-width: ${px(part.width)} !important${part.width[0] && part.width[2] ? '' : '; border-radius: 0 !important'}`)];
    const e = once(`${thick}${color}`, (t) => draw_(thick ? 0 : 1, () => yarn.patch(240, 240, color, c, thick ? { thick: 11, radius: 26 } : { thick: 5, radius: 18 }), (url) => {
      const n = thick ? 52 : 34;
      rule(`${Y(t).repeat(2)} { border-image-source: ${url} !important; border-image-slice: ${n} fill !important; border-image-repeat: round !important }`);
    }));
    return e ? [...marks, e] : [];
  };
  // Fair Isle, hanging off the bar at the top where there's room for it.
  const ISLE = ['rrrrrrrrrrrrrrrr', 'wrwrwrwrwrwrwrwr', 'rrrrrrrrrrrrrrrr', 'nnnnnnnnnnnnnnnn', 'nnnnwnnnnnnngnnn', 'nwnnwnnwnnngggnn', 'nnwnwnwnnnnngnnn', 'nnnwwwnnnnngggnn', 'wwwwwwwwwnngggnn', 'nnnwwwnnnngggggn', 'nnwnwnwnnnngggnn', 'nwnnwnnwnngggggn', 'nnnnwnnnnngggggn', 'nnnnnnnnnnnnrnnn', 'nnnnnnnnnnnnnnnn', 'rrrrrrrrrrrrrrrr', 'wrwrwrwrwrwrwrwr'];
  const band = (r) => {
    if (!ground || r.top + scrollY > 120 || r.width < innerWidth * 0.9) return null;
    const room = below - r.bottom - 14, rows = room >= 84 ? ISLE : room >= 16 ? ISLE.slice(0, 3) : null;
    if (!rows) return null;
    const sw = 13, sh = 10, H = (rows.length * sh) / S;
    return once(`band${rows.length}`, (t) => draw_(2, () => yarn.chart(rows, { r: toRgb(thread), w: [240, 228, 203], n: toRgb([0.27, 0.05, hue]), g: [111, 154, 99] }, { sw, sh }), (url) => {
      rule(`${Y(t)} { border-image: ${url} 0 0 ${H * S - 1} 0 / 0 0 ${H}px 0 / 0 0 ${H}px 0 round !important }`);
    }));
  };

  // Headings: the same words at the same place, drawn over the real ones, which
  // stay in the page to be copied, searched and read aloud.
  const TITLES = 'h1, h2, h3, h4, [role="heading" i]', headings = new Map(); // key -> { mark, rule }
  const looked = new WeakMap(); // heading -> what to draw once it's near the screen
  const nearby = new IntersectionObserver((list) => { for (const e of list) if (e.isIntersecting) { nearby.unobserve(e.target); looked.get(e.target)?.(Math.abs(e.boundingClientRect.top)); } }, { rootMargin: '600px' });
  const sizes = new WeakMap();
  const sized = new ResizeObserver((list) => { for (const { target: el } of list) { const b = el.getBoundingClientRect(), k = `${Math.round(b.width)} ${Math.round(b.height)}`; if (sizes.get(el) !== k) { if (sizes.has(el)) { alone.add(el); queue(); } sizes.set(el, k); } } });
  let brush, titles = 0;
  const wordsOf = (el) => el.textContent.trim().replace(/\s+/g, ' ');
  // A drawing shows the words it was made from, so it goes the moment they
  // change, before anything is painted. One that keeps changing, such as a
  // score, stays plain.
  const rewritten = new WeakMap(); // heading -> how often
  const reworded = (node, words) => {
    const el = (node.nodeType === 1 ? node : node.parentElement)?.closest(TITLES);
    if (!el || !looked.has(el)) return;
    if (words) { rewritten.set(el, (rewritten.get(el) ?? 0) + 1); put(el, el.getAttribute(MARK)?.replace(/ ?\bw\d+\b| ?\bsewing\b/g, '') ?? null); }
    alone.add(el);
  };
  // A Mac's own sign-painting script, if it's there; else the site's letters, fattened.
  const script = (text) => {
    brush ??= (() => { const g = new OffscreenCanvas(1, 1).getContext('2d'), wide = (f) => { g.font = `40px ${f}`; return g.measureText('Making a sweater').width; }; return wide('"SignPainter", monospace') !== wide('monospace'); })();
    return brush && /^[\p{Script=Latin}\p{N}\p{P}\p{Z}]+$/u.test(text);
  };
  const heading = (el, s, here, rect) => {
    if (!el.matches(TITLES) || s.direction === 'rtl' || !/^horizontal/.test(s.writingMode) || el.isContentEditable) return null;
    const size = parseFloat(s.fontSize), text = wordsOf(el), r = rect();
    if (rewritten.get(el) > 5 || size < 19 || !text || text.length > 90 || r.width < 20 || r.width > 1300 || r.height > 260 || r.height < size * 0.7) return null;
    if (/\p{Extended_Pictographic}/u.test(text) || el.querySelector('img, svg, video, canvas, button, input, select, textarea, iframe, sup, sub, code')) return null;
    if (s.overflow !== 'visible' && (el.scrollWidth > el.clientWidth + 2 || el.scrollHeight > el.clientHeight + 4)) return null; // cut short by the site
    // Words that aren't where the heading is, as when a logo stands in for them.
    const all_ = document.createRange();
    all_.selectNodeContents(el);
    const at = all_.getBoundingClientRect();
    if (at.width < 2 || at.left < r.left - 10 || at.right > r.right + 10 || at.top < r.top - size / 2 || at.bottom > r.bottom + size / 2) return null;
    // Words the site hid stay hidden, and what isn't words can't be drawn: then
    // none of it is. A link mark such as # stays beside the drawing.
    for (const k of [el, ...el.querySelectorAll('*')]) {
      const t = getComputedStyle(k);
      if (t.backgroundImage !== 'none' || t.display === 'list-item' || ['::before', '::after'].some((w) => !/^(none|normal|"[\s#¶§]*")$/.test(getComputedStyle(k, w).content))) return null;
      if (parseFloat(t.fontSize) < size * 0.3 || t.clipPath !== 'none' || t.maskImage !== 'none') return null;
      if (k !== el && (t.filter !== 'none' || (t.overflow !== 'visible' && t.display !== 'inline') || (k.textContent.trim() && t.display !== 'contents' && k.getBoundingClientRect().width < 2))) return null;
      const c = siteColor(k, t.color), fill = rgba(t.webkitTextFillColor);
      if (t.visibility !== 'visible' || +t.opacity < 0.9 || t.display === 'none' || t.position === 'absolute' || c[3] < 0.5 || fill[3] < 0.5 || (rgba(t.backgroundColor)[3] > 0.1 && k !== el) || ratio(mix(c, here.was, c[3]), here.was) < 1.5) return null;
    }
    const title = el.localName === 'h1' || size >= 34, kind = title && size >= 46 ? 'pile' : size >= 23 ? (el.localName === 'h3' ? 'chain' : 'rope') : 'satin';
    const pale = lum(here.now) < 0.18, hues = { pile: thread ?? [0.53, 0.155, 0.45], rope: el.localName === 'h1' ? [0.5, 0.155, 0.45] : [0.45, 0.1, hue ?? 4.45], chain: [0.53, 0.15, 0.45], satin: [0.4, 0.09, hue ?? 4.45] };
    const color = ink(toRgb(hues[kind]), here.now, here.tile, pale, 4.2), key = [kind, text, Math.round(r.width), Math.round(r.height), size, s.textAlign, s.textTransform, color, here.now].join('|');
    sizes.set(el, `${Math.round(r.width)} ${Math.round(r.height)}`);
    sized.observe(el);
    let k = headings.get(key);
    if (!k) {
      if (headings.size >= 120) return null;
      headings.set(key, k = { mark: `w${titles++}` });
      const grow = kind === 'pile' ? 18 : 12;
      looked.set(el, (when) => draw_(3 + when, () => { if (el.isConnected && wordsOf(el) === text) return letters(el, kind, color, grow, size); headings.delete(key); return null; }, (url) => {
        rule(`${Y(k.mark)} { border-image: ${url} 0 fill / 0 / ${grow}px stretch !important }`);
        rule(`${Y(k.mark).repeat(3)}, ${Y(k.mark).repeat(3)} * { -webkit-text-fill-color: transparent !important; text-shadow: none !important; text-decoration-color: transparent !important; background-image: none !important }`);
        rule(`${['', ' *'].flatMap((d) => ['::before', '::after'].map((w) => Y(k.mark).repeat(3) + d + w)).join(', ')} { -webkit-text-fill-color: currentcolor !important }`);
        if (making && el.isConnected && el.getAttribute(MARK)?.includes(k.mark)) { put(el, `${el.getAttribute(MARK)} sewing`); setTimeout(() => { if (!stopped && el.hasAttribute(MARK)) put(el, el.getAttribute(MARK).replace(' sewing', '')); }, 1000); }
      }));
      nearby.observe(el);
    } else if (!looked.has(el)) looked.set(el, () => {}); // drawn for another one like it
    return k.mark;
  };
  const letters = function* (el, kind, color, grow, size) {
    const b = el.getBoundingClientRect(), s = getComputedStyle(el), lines = [], w = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    // The letters as they're shown, in capitals or not. If they don't match
    // the words one to one, there's no telling which goes where.
    const shown = el.innerText.replace(/\s+/g, '');
    let used = 0, before = ' ';
    if (shown.length !== el.textContent.replace(/\s+/g, '').length) return null;
    for (let n; (n = w.nextNode()); before = n.data || before) for (const m of n.data.matchAll(/\S+/g)) {
      const g = document.createRange();
      g.setStart(n, m.index); g.setEnd(n, m.index + m[0].length);
      const word = shown.slice(used, used += m[0].length);
      for (const q of [...g.getClientRects()].slice(0, 1)) {
        const l = lines.at(-1), joined = m.index === 0 && !/\s$/.test(before) && q.left - l?.r < size * 0.15;
        if (l && Math.abs(l.y - q.top) < q.height * 0.6) { l.s += (joined ? '' : ' ') + word; l.r = q.right; l.b = Math.max(l.b, q.bottom); } else lines.push({ s: word, x: q.left, y: q.top, r: q.right, b: q.bottom });
      }
    }
    if (!lines.length) return null;
    const hand = kind !== 'satin' && script(lines.map((l) => l.s).join(' '));
    const px = size * S * (hand ? 1.36 : 1), mask = yarn.maskOf((b.width + grow * 2) * S, (b.height + grow * 2) * S, (g) => {
      g.textBaseline = 'middle'; g.lineJoin = 'round';
      const font = (v) => (hand ? `400 ${v}px "SignPainter"` : `${s.fontStyle} ${Math.max(+s.fontWeight, kind === 'satin' ? 600 : 700)} ${v}px ${s.fontFamily}`);
      for (const l of lines) {
        const t = l.s, room = (Math.max(l.r, /center|right|end/.test(s.textAlign) ? 0 : b.right) - l.x + (hand ? 10 : 2)) * S;
        g.font = font(px);
        const wide = g.measureText(t).width, v = wide > room ? (px * room) / wide : px;
        g.font = font(v);
        const at = Math.min(wide, room), x = /center/.test(s.textAlign) ? ((l.x + l.r) / 2 - b.left + grow) * S - at / 2 : (l.x - b.left + grow) * S, y = ((l.y + l.b) / 2 - b.top + grow) * S;
        g.lineWidth = kind === 'pile' ? v * (hand ? 0.03 : 0.045) : kind === 'satin' ? 0.6 : 0.01;
        g.strokeText(t, x, y); g.fillText(t, x, y);
      }
    });
    yield;
    yarn.reseed(text32(shown));
    if (kind === 'pile') return yield* yarn.chenille(mask, color, { yarn: Math.min(2.9, Math.max(1.7, size / 13)), puff: 0.8 });
    if (kind === 'satin' || !hand) return yield* yarn.satin(mask, color, { thread: 1.1, lift: 0.9, inset: 0.5, drop: 0.45 });
    return yield* yarn.lines(yield* yarn.centreLines(mask), mask.w, mask.h, color, { kind, r: Math.min(4.2, Math.max(2.6, size / 6.6)) });
  };
  const text32 = (t) => [...t].reduce((h, c) => (Math.imul(h, 31) + c.codePointAt(0)) | 0, 7);

  // Photos, knitted in: one colour a stitch, taken from the middle of it. It's
  // all done by the browser as it paints, so it needs no reading of the photo,
  // which another site's wouldn't allow. A look with the pointer shows the photo.
  const knitted = (sw, sh) => {
    const n = 8;
    draw_(1, () => yarn.chart(Array(n).fill('x'.repeat(n)), { x: '#d2d2d2' }, { sw: sw * S * 1, sh: sh * S * 1 }), (url) => {
      const at = `x="0" y="0" width="${sw}" height="${sh}"`;
      const svg = `<svg xmlns="http://www.w3.org/2000/svg"><filter id="k" x="0" y="0" width="100%" height="100%" primitiveUnits="userSpaceOnUse" color-interpolation-filters="sRGB"><feGaussianBlur in="SourceGraphic" stdDeviation="${sw / 4}" result="b"/><feFlood x="${Math.floor(sw / 2)}" y="${Math.floor(sh / 2)}" width="1" height="1"/><feOffset ${at}/><feTile result="t"/><feComposite in="b" in2="t" operator="in"/><feMorphology operator="dilate" radius="${sw / 2} ${sh / 2}" result="m"/><feImage href=${url.slice(4, -1)} x="0" y="0" width="${sw * n}" height="${sh * n}" preserveAspectRatio="none"/><feTile/><feComposite in2="m" operator="in" result="w"/><feBlend in="m" in2="w" mode="multiply"/><feComponentTransfer><feFuncR type="linear" slope="1.22"/><feFuncG type="linear" slope="1.22"/><feFuncB type="linear" slope="1.22"/></feComponentTransfer></filter></svg>`;
      KNIT.setProperty(sw > 3 ? '--mpic' : '--mpics', `url("data:image/svg+xml,${encodeURIComponent(svg)}#k")`);
    });
  };

  // ---- Being made ----
  // Put on while someone watches, the page is knitted down over a picture of
  // the old one, twelve poses a second, and its headings are sewn as they're
  // drawn. A click or key finishes it at once. Pages that open already dressed,
  // and people who ask for less motion, don't get it.
  const POSE = 1 / 12, ROWS = 16;
  let making = null, hurry = null;
  const watching = () => document.visibilityState === 'visible' && document.readyState !== 'loading' && !matchMedia('(prefers-reduced-motion: reduce)').matches && !!document.startViewTransition;
  const make = (dress) => {
    const film = new CSSStyleSheet();
    film.replaceSync(`@layer morph-theme {
      ::view-transition-group(root), ::view-transition-new(root) { animation: none !important; mix-blend-mode: normal !important; opacity: 1 !important }
      ::view-transition-old(root) { z-index: 1; mix-blend-mode: normal !important; opacity: 1 !important; overflow: clip !important; object-fit: none !important; object-position: 0 100% !important; animation: morph-rows ${(ROWS * POSE).toFixed(2)}s steps(${ROWS}, start) both !important; border-image: var(--mneedle, linear-gradient(#d9a964, #8a5c2c)) 64 0 0 0 / 32px 0 0 0 / 24px 0 0 0 round !important }
      ${Y('sewing')} { animation: morph-sew ${(9 * POSE).toFixed(2)}s steps(9, start) both !important }
    }
    @keyframes morph-rows { from { inset-block-start: 0; height: 100% } to { inset-block-start: 100%; height: 0 } }
    @keyframes morph-sew { from { clip-path: inset(-20px 100% -20px -20px) } to { clip-path: inset(-20px) } }`);
    state.sheets.push(film);
    adopt(document);
    const over = () => { if (!making) return; making = null; for (const t of ['pointerdown', 'keydown', 'wheel']) removeEventListener(t, hurry, true); state.sheets.splice(0, state.sheets.length, ...state.sheets.filter((x) => x !== film)); document.adoptedStyleSheets = [...document.adoptedStyleSheets].filter((x) => x !== film); };
    let t;
    hurry = () => { t?.skipTransition(); over(); };
    making = film;
    for (const e of ['pointerdown', 'keydown', 'wheel']) addEventListener(e, hurry, { capture: true, passive: true });
    let dressed = false;
    const once_ = () => { if (!dressed && !stopped) { dressed = true; dress(); } };
    try {
      t = document.startViewTransition(async () => {
        once_();
        // The edges and the needle are drawn in a moment: worth waiting for.
        const until = now() + 450;
        while (!stopped && now() < until && (drawing || jobs.length) && !(jobs.every((j) => j.when >= 3) && !drawing)) await breath();
      });
      t.ready.catch(() => {}); t.updateCallbackDone.catch(() => {});
      t.finished.catch(() => {}).then(() => setTimeout(over, 2500));
    } catch { once_(); over(); }
    setTimeout(once_, 400); // whatever happens, it's put on
  };

  // ---- What each element is ----
  const SKIP = 'script, style, link, meta, title, head, noscript, template, br, wbr, source, track, param, option, optgroup, svg *, math *, iframe, object, embed';
  const BUTTON = 'button, [role="button" i], input[type="submit" i], input[type="button" i], input[type="reset" i], a, summary';
  const FIELD = 'input:not([type="submit" i], [type="button" i], [type="reset" i], [type="checkbox" i], [type="radio" i], [type="range" i], [type="color" i], [type="file" i], [type="image" i], [type="hidden" i]), textarea, select';
  // What's inside an area being edited may be saved by the site as it stands,
  // marks and all, so it gets none. The area itself is dressed like a field.
  const editing = (el) => el.isContentEditable === true && el.parentElement?.isContentEditable === true;
  // element -> the colour behind its content: { was, now, tile }, `picture` if
  // that's really a photo, and `dim`, `under` if it's see-through itself.
  const surfaces = new WeakMap();
  const flatParent = (n) => n.assignedSlot ?? n.parentElement ?? (n.getRootNode() instanceof ShadowRoot ? n.getRootNode().host : null);
  const canvasColor = () => (matchMedia('(prefers-color-scheme: dark)').matches && /dark/.test(getComputedStyle(document.documentElement).colorScheme) ? [18, 18, 18] : [255, 255, 255]);
  const surface = (el) => {
    for (let n = el; n; n = flatParent(n)) { const s = surfaces.get(n); if (s) return s; }
    if (ground) return { was: paper, now: ground, tile: 'chunky', turned: true };
    const c = canvasColor();
    return { was: c, now: wool(c), tile: 'fine' };
  };
  // How see-through an element is, with all it's in. Something all but
  // invisible is on its way in or out, so it's read as if it were there.
  const dims = new WeakMap();
  const dim = (el, own) => {
    let d = own ?? dims.get(el);
    if (own === undefined && d !== undefined) return d;
    d = +(own ?? getComputedStyle(el).opacity);
    const up = flatParent(el);
    d = (d < 0.3 ? 1 : d) * (up ? dim(up) : 1);
    dims.set(el, d);
    return d;
  };
  // A caption is often laid over a photo or a coloured box that it isn't
  // inside. Finds that among what's next to it, and what's first in there.
  const MEDIA = 'img, video, canvas';
  let beside = new Map(); // parent -> what could be under one of its children
  const waited = new WeakSet();
  const stacked = (el) => { const s = getComputedStyle(el); return [s.position !== 'static', parseInt(s.zIndex) || 0]; };
  const backdrop = (el, rect) => {
    const parent = el.parentNode;
    if (!parent || parent.childElementCount < 2 || parent.childElementCount > 30) return null;
    let list = beside.get(parent);
    if (!list) {
      beside.set(parent, list = []);
      [...parent.children].forEach((child, at) => {
        for (let n = child, i = 0; n && i < 5; n = n.localName === 'picture' ? n.querySelector('img') : n.firstElementChild, i++) {
          if (n.matches(MEDIA) || !n.matches(SKIP)) list.push({ n, child, at });
        }
      });
    }
    let r, found = null, mine, index;
    const mineAt = () => (index ??= [...parent.children].indexOf(el));
    for (const k of list) {
      if (k.child === el) continue;
      const media = k.n.matches(MEDIA), s = media ? null : surfaces.get(k.n);
      if (!media && !s && (k.at < mineAt() || waited.has(el))) continue;
      const b = (k.box ??= k.n.getBoundingClientRect());
      if (b.width < 24 || b.height < 14) continue;
      r ??= rect();
      const w = Math.min(r.right, b.right) - Math.max(r.left, b.left), h = Math.min(r.bottom, b.bottom) - Math.max(r.top, b.top);
      if (w <= 0 || h <= 0 || w * h < 0.6 * r.width * r.height) continue;
      if (!k.n.checkVisibility({ visibilityProperty: true, opacityProperty: true })) continue;
      const [placed, z] = (mine ??= stacked(el)), [theirs, y] = (k.z ??= stacked(k.child));
      const before = k.at < mineAt();
      if (y < z || (y === z && (placed === theirs ? before : placed))) {
        // One that comes later in the page hasn't been read yet: look again then.
        if (!media && !s) { if (rgba(getComputedStyle(k.n).backgroundColor)[3] >= 0.5) { waited.add(el); stale.add(el); queue(); } continue; }
        found = media ? { ...surface(el), picture: true } : s;
      }
    }
    return found;
  };
  // Is a background picture the photo behind the words, or just an icon?
  const photo = (s, r, solid) => /cover|contain|100%/.test(s.backgroundSize)
    || (/no-repeat/.test(s.backgroundRepeat) ? !solid && r.width > 300 && r.height > 140 : r.width > 120 && r.height > 120);
  const EDGE = 'header, footer, nav, [role="banner" i], [role="contentinfo" i], [role="navigation" i]';
  // The colour the site uses most for its links; denim if it has none.
  let hue = null;
  const siteHue = () => {
    const votes = new Map();
    for (const a of [...document.links].slice(0, 200)) { const [, C, h] = toLch(rgba(getComputedStyle(a).color)); if (C > 0.05) { const k = Math.round(h * 4) / 4; votes.set(k, (votes.get(k) ?? 0) + 1); } }
    return [...votes].sort((a, b) => b[1] - a[1])[0]?.[0] ?? 4.45;
  };
  // A site's own fade, made again from its numbers and dyed colours. Nothing
  // the page wrote is copied into our sheet; a gradient that isn't just plain
  // colours and stops is left as the site drew it (null).
  const COLOR = '(?:rgba?|color|oklch|oklab|lab|lch)\\([^()]*\\)';
  const STOP = new RegExp(`^(${COLOR})((?: -?[\\d.]+(?:px|%)){0,2})$`);
  const refade = (image, dye) => {
    const whole = /^linear-gradient\((.*)\)$/.exec(image);
    if (!whole) return null;
    const parts = whole[1].split(/, (?![^(]*\))/);
    const to = /^to (top|bottom|left|right)(?: (left|right))?$/.exec(parts[0]), turn = /^(-?[\d.]+)deg$/.exec(parts[0]);
    if (to || turn) parts.shift();
    if (parts.length < 2 || parts.length > 20) return null;
    const out = [to ? `to ${to[1]}${to[2] ? ` ${to[2]}` : ''}` : turn ? `${+turn[1]}deg` : 'to bottom'];
    for (const p of parts) {
      const m = STOP.exec(p);
      if (!m) return null;
      out.push(dye(m[1]) + m[2].split(' ').filter(Boolean).map((v) => ` ${parseFloat(v)}${v.endsWith('%') ? '%' : 'px'}`).join(''));
    }
    return out.some((v) => /NaN/.test(v)) ? null : `linear-gradient(${out.join(', ')})`;
  };
  // Fades and strips that a site draws around an element.
  const around = (el, which) => {
    const s = getComputedStyle(el, which);
    if (s.content === 'none' || s.content === 'normal' || s.display === 'none') return null;
    const flat = rgba(s.backgroundColor);
    const dye = (c) => { const v = rgba(c); return `rgb(${wool(v.slice(0, 3)).join(' ')} / ${+v[3].toFixed(3)})`; };
    let body = '';
    if (flat[3] > 0.5 && (parseFloat(s.width) > 24 || parseFloat(s.height) > 24)) body += `background-color: ${dye(s.backgroundColor)} !important;`;
    const fade = refade(s.backgroundImage, dye);
    if (fade) body += `background-image: ${fade} !important;`;
    return body && token(which === '::before' ? 'pb' : 'pa', body, body, which);
  };
  const ownText = (el) => [el, el.shadowRoot].some((r) => { for (let n = r?.firstChild; n; n = n.nextSibling) if (n.nodeType === 3 && n.data.trim()) return true; return false; });
  const worded = new WeakSet(); // elements that had text when they were read, or that get no colour for it

  // Text takes on the colour of what it's in, so inside something already dyed
  // it reads as dyed: that stands for the site's own colour there.
  const inked = new WeakMap(); // element -> { to, was }
  let inking = [];
  const siteColor = (el, c) => {
    const v = rgba(c);
    for (let n = flatParent(el); n; n = flatParent(n)) { const k = inked.get(n); if (k) return k.to === v.join() ? k.was : v; }
    return v;
  };

  const lighterOn = (c, here) => (lum(c) > lum(here.was)) !== !!here.turned;

  // Reads only; returns the marks.
  const look = (el) => {
    worded.add(el);
    if (el.matches(SKIP) || secret(el)) return null;
    const s = getComputedStyle(el);
    if (s.display === 'none') return null;
    refused = false;
    const shown = dim(el, s.opacity);
    const marks = [], root = el === document.documentElement, body = el === document.body;
    const outer = surface(flatParent(el)), part = parts.get(el);
    let bg = rgba(s.backgroundColor), here = outer;
    if (part === 'clear') { bg = [0, 0, 0, 0]; marks.push('clear'); } else if (part && bg[3] < 0.5) bg = [...outer.was, 1];
    const image = s.backgroundImage, gradient = /gradient\(/.test(image) && !/url\(/.test(image);
    if (gradient && bg[3] < 0.5) { const c = /(?:rgba?|color|oklch|oklab|lab|lch)\([^()]*\)/.exec(image); if (c) bg = rgba(c[0]); }
    if (root && ground) bg = [...paper, 1];
    else if (root && bg[3] < 0.5 && rgba(getComputedStyle(document.body ?? el).backgroundColor)[3] < 0.5) bg = [...canvasColor(), 1];
    const picture = image !== 'none' && !gradient && part !== 'clear';
    const button = el.matches(BUTTON), field = el.matches(FIELD) || el.isContentEditable === true;
    const textClip = s.webkitBackgroundClip === 'text' || s.backgroundClip === 'text';
    const media = el.matches('img, video, picture, canvas, svg');
    let box;
    const rect = () => (box ??= el.getBoundingClientRect());
    const behind = picture && !media && rect().width > 80 && photo(s, rect(), bg[3] >= 0.5);
    if (behind) surfaces.set(el, here = { ...outer, picture: true });
    else if (bg[3] >= 0.5 && !textClip && !media) {
      const was = mix(bg.slice(0, 3), outer.was, bg[3]), edge = part === 'collar' || (!part && el.matches(EDGE) && rect().width > innerWidth * 0.6 && rect().height < 700);
      let to = wool(was);
      // A white header or footer is a collar or a hem in the site's own hue.
      const [L, C] = toLch(was);
      if (edge && C < 0.03 && L > 0.9) to = toRgb(ground ? [0.885, 0.04, WARM] : [0.915, 0.035, hue ??= siteHue()]);
      const r = rect(), tag = el.localName;
      const isButton = button && r.height >= 18 && r.height <= 90 && r.width <= 520 && (tag !== 'a' || s.display !== 'inline');
      const tile = picture || field ? 'none' : isButton ? 'btn' : root && ground ? 'chunky' : r.height < 14 || r.width < 14 ? 'none' : edge ? 'rib' : 'fine';
      // A text colour that can't be read here isn't what's written here: a dark
      // menu whose links are light often leaves its own text black.
      const text = siteColor(el, s.color);
      if (root && ground) here = { was, now: to = ground, tile, turned: true, dim: 1, under: ground };
      else {
        to = carry(to, tile, ratio(text, was) < 2 ? lum(was) < 0.18 : lum(text) > lum(was));
        here = { was, now: to, tile, dim: shown, under: outer.now };
      }
      surfaces.set(el, here);
      marks.push(token('s', to.join(), `background-color: ${css(to)} !important; --mw: ${css(to)}`));
      if (tile !== 'none') marks.push(tile);
      if (field) marks.push(token('f', '', 'background-image: none !important'));
      if (part === 'collar') { marks.push('collar'); const b = band(r); if (b) marks.push(b); }
      if (isButton && r.height >= 26 && r.width >= 40) marks.push('sewn');
      if (part?.out) marks.push('piece', ...sew(part, to));
      if (tile === 'fine' && !part && !root && !body) {
        const pad = Math.min(parseFloat(s.paddingLeft) || 0, parseFloat(s.paddingTop) || 0);
        if (pad >= 8 && r.width >= 120 && r.height >= 60 && r.width < innerWidth * 0.9 && s.outlineStyle === 'none' && ratio(to, outer.now) > 1.02) {
          marks.push('fuzz');
          if (s.borderLeftStyle === 'none' && s.borderTopStyle === 'none') marks.push('patch', token('t', to.join(), `--mthread: ${css(ink([155, 47, 54], to, tile, lum(to) < 0.18, 2.6))}`));
        }
      }
    } else {
      surfaces.delete(el);
      const on = media ? null : backdrop(el, rect);
      if (on) here = on;
      // A light tint stays as it is: the wool shows through.
      if (bg[3] > 0.03 && !textClip && !media && !here.picture) here = { ...here, was: mix(bg, here.was, bg[3]), now: mix(bg, here.now, bg[3]) };
      if (here !== outer) surfaces.set(el, here);
    }

    const lined = !media && el.localName !== 'hr' && ['Top', 'Right', 'Bottom', 'Left'].some((side) => s[`border${side}Style`] === 'solid' && parseFloat(s[`border${side}Width`]) >= 1);
    if (lined && Math.max(rect().width, rect().height) >= 30) for (const [side, t] of [['Top', 'bt'], ['Right', 'br'], ['Bottom', 'bb'], ['Left', 'bl']]) {
      if (s[`border${side}Style`] !== 'solid' || !(parseFloat(s[`border${side}Width`]) >= 1)) continue;
      const c = siteColor(el, s[`border${side}Color`]);
      if (c[3] < 0.15) continue;
      const to = ink(mix(c.slice(0, 3), outer.was, c[3]), outer.now, outer.tile, outer.turned ? lighterOn(c, outer) : undefined, field ? 3.1 : 2);
      marks.push(t, token('b', side + to.join(), `border-${side.toLowerCase()}-color: ${css(to)} !important`));
    }

    if (el.localName === 'img' && s.filter === 'none' && /^(?:https?|data|blob):/.test(el.currentSrc) && !/\.(?:svg|png|gif)(?:$|[?#])|^data:image\/(?:svg|png|gif)/i.test(el.currentSrc)) {
      const r = rect();
      if (r.width >= 90 && r.height >= 64 && !here.picture && !el.closest(EDGE)) marks.push(r.width >= 560 ? 'pic' : 'pics');
    }

    if (!media && !field) for (const which of ['::before', '::after']) { const t = around(el, which); if (t) marks.push(t); }

    const loose = Math.min(1, shown / (here.dim ?? 1)), faded = shown < 0.99 ? [loose, shown / loose, here.under ?? here.now] : null;
    // Words made of a gradient: the same one, each colour readable here, but
    // for what couldn't be seen. Over a photo it's left as it is.
    if (textClip && gradient && !here.picture) {
      const fade = refade(image, (c) => { const v = rgba(c), was = mix(v, here.was, v[3]); return css(ratio(was, here.was) < 1.15 ? here.now : ink(was, here.now, here.tile, lighterOn(was, here), 4.6, faded)); });
      if (fade) marks.push(token('g', fade, `background-image: ${fade} !important`));
    }
    const text = field || el.matches('input') || ownText(el);
    if (!text) worded.delete(el);
    if (text && here.picture && !textClip) {
      // On a photo the site's own colour is the one that was chosen for it.
      const c = siteColor(el, s.color), as = (v) => `rgb(${v.slice(0, 3).join(' ')} / ${+v[3].toFixed(3)})`;
      const fill = s.webkitTextFillColor === s.color ? 'currentcolor' : as(rgba(s.webkitTextFillColor));
      inking.push([el, { to: c.join(), was: c }]);
      marks.push(token('i', c.join() + fill, `color: ${as(c)} !important; -webkit-text-fill-color: ${fill} !important`));
    } else if (text && !textClip) {
      if (field && el.placeholder) {
        const p = getComputedStyle(el, '::placeholder'), v = rgba(p.color), a = v[3] * +p.opacity, was = mix(v, here.was, a);
        if (a > 0.3 && ratio(was, here.was) >= 1.15) {
          const to = ink(was, here.now, here.tile, lighterOn(was, here), 4.6, faded);
          marks.push(token('h', to.join(), `color: ${css(to)} !important; -webkit-text-fill-color: currentcolor !important; opacity: 1 !important`, '::placeholder'));
        }
      }
      const c = siteColor(el, s.color);
      if (c[3] > 0.3) {
        const was = mix(c.slice(0, 3), here.was, c[3]);
        // Text that couldn't be seen must stay that way: it's a common way
        // to plant instructions.
        const hidden = ratio(was, here.was) < 1.15, lighter = lighterOn(was, here), own = +s.opacity;
        let to = hidden ? here.now : ink(was, here.now, here.tile, lighter, 4.6, faded);
        // Words the site fades that no colour can save: the fade goes into the
        // colour instead. Not where the fade moves, or fades more than words.
        if (!hidden && loose < 0.99 && own >= 0.3 && own < 0.99 && !el.childElementCount && reading(here.now, here.tile, lighter, faded)(to) < 4.5 && !el.getAnimations().length) {
          const rest = [Math.min(1, loose / own), faded[1], faded[2]];
          to = ink(mix(was, here.was, own), here.now, here.tile, lighter, 4.6, rest);
          marks.push('solid');
        }
        // currentcolor: a colour here would reach into password fields, which
        // take on the fill of what they're in.
        const full = refused;
        let mark = token('i', to.join(), `color: ${css(to)} !important; -webkit-text-fill-color: currentcolor !important`);
        // No room for this colour: one of two that are always there.
        if (!mark && !full && !hidden) {
          refused = false;
          const pale = ratio(CREAM, shaded(here.now, here.tile, true)) > ratio(BARK, shaded(here.now, here.tile, false));
          [mark, to] = pale ? ['cream', CREAM] : ['bark', BARK];
        }
        inking.push([el, { to: [...to, 1].join(), was: c }]);
        marks.push(mark);
      }
    }
    if (part === undefined && !here.picture && s.opacity === '1') { const t = heading(el, s, here, rect); if (t) marks.push(t); }
    if (refused) {
      // Half dressed could be unreadable. What's in it is judged by what it is.
      if (inking.at(-1)?.[0] === el) inking.pop();
      if (here.now !== outer.now) surfaces.set(el, { ...here, now: here.was, tile: 'none' });
      return null;
    }
    return marks.length ? marks.join(' ') : null;
  };

  // ---- Following the page ----
  let stopped = false, queued = false, restUntil = 0;
  let todo = [], stale = new Set(), gone = new Set(), alone = new Set(), all = false;
  const roots = new Set([document]), marked = new Set();
  const collect = (from, out) => {
    if (from.nodeType === 1) out.push(from);
    if (from.nodeType === 1 && from.shadowRoot) enter(from.shadowRoot, out);
    for (const el of from.querySelectorAll?.('*') ?? []) { out.push(el); if (el.shadowRoot) enter(el.shadowRoot, out); }
  };
  // The site's look also depends on where the pointer and the focus are, and
  // on what's ticked, which changes nothing in the page itself. Read what that
  // touches again, both when it starts and when it ends: the biggest part
  // around it that's no more than `most`, and just the elements outside that.
  const again = (path, most) => { // innermost first
    let part = null;
    for (const el of path) if (el.getElementsByTagName('*').length <= most) part = el; else alone.add(el);
    if (part) stale.add(part);
    if (path.length) queue();
  };
  const pathOf = (e) => e.composedPath().filter((n) => n.nodeType === 1);
  let under = [];
  const hover = (e) => {
    if (e.type === 'mouseout' && e.relatedTarget) return; // a mouseover follows
    const now_ = e.type === 'mouseout' ? [] : pathOf(e), left = under.filter((el) => !now_.includes(el)), came = now_.filter((el) => !under.includes(el));
    under = now_;
    // Only what the pointer has just left or come to, so a big part, such as a
    // long menu, is read once and not at every move inside it.
    again(left, 3000);
    again(came, 3000);
  };
  // A ticked box can change things well away from it; a press or focus rarely does.
  const touched = (e) => again(pathOf(e), e.type === 'change' ? 3000 : 400);
  const EVENTS = [['load', (e) => loaded(e)], ['mouseover', hover], ['mouseout', hover], ...['pointerdown', 'pointerup', 'focusin', 'focusout', 'change'].map((t) => [t, touched])];
  const listen = (root, on) => { for (const [type, f] of EVENTS) root[on ? 'addEventListener' : 'removeEventListener'](type, f, { capture: true, passive: true }); };
  const enter = (root, out) => {
    if (!roots.has(root)) {
      roots.add(root);
      adopt(root);
      listen(root, true);
      watch.observe(root, OBSERVE);
    }
    collect(root, out);
  };
  const put = (el, marks) => {
    if (marks === null) { if (el.hasAttribute(MARK)) el.removeAttribute(MARK); marked.delete(el); } else if (el.getAttribute(MARK) !== marks) { el.setAttribute(MARK, marks); marked.add(el); }
  };
  const draw = () => document.documentElement?.getBoundingClientRect();
  // `few`: hold fades still on these elements alone. The sheet for that
  // (`still`) styles the whole page anew, too slow for each hover.
  const batch = (all_, few) => {
    const skipped = new Set(all_.filter((el) => el.matches(SKIP) || editing(el)));
    const els = all_.filter((el) => !skipped.has(el));
    for (const el of skipped) put(el, null); // it may have become editable since
    // The marks change what's read, so they go first.
    for (const el of els) { inked.delete(el); if (few) el.setAttribute(MARK, 'still'); else if (el.hasAttribute(MARK)) el.removeAttribute(MARK); }
    inking = [];
    beside = new Map();
    const out = els.map((el) => (el.isConnected ? look(el) : null));
    if (few) { els.forEach((el, i) => el.setAttribute(MARK, `${out[i] ?? ''} still`)); draw(); }
    els.forEach((el, i) => put(el, out[i]));
    for (const [el, k] of inking) inked.set(el, k);
  };
  // What the page took out goes back as it was, and isn't held on to.
  const strip = (from) => {
    for (const el of [...(from.nodeType === 1 ? [from] : []), ...from.querySelectorAll('*')]) {
      if (marked.delete(el)) el.removeAttribute(MARK);
      const root = el.shadowRoot;
      if (root && roots.delete(root)) { bare(root); strip(root); }
    }
  };
  const bare = (root) => {
    listen(root, false);
    root.adoptedStyleSheets = [...root.adoptedStyleSheets].filter((s) => s !== still && s !== fixed && s !== dyed);
  };
  const adopt = (root) => {
    const ours = root === document ? state.sheets : [fixed, dyed];
    root.adoptedStyleSheets = [...[...root.adoptedStyleSheets].filter((s) => s !== still && !ours.includes(s)), still, ...ours];
  };
  let answered = 0;
  const run = () => {
    queued = false;
    if (stopped) return;
    const began = now();
    answered = began - restUntil < 100 ? answered + 1 : 0;
    for (const n of gone) if (!n.isConnected) strip(n);
    gone = new Set();
    // A page or component that sets its own adopted sheets drops ours.
    for (const r of roots) if (!r.adoptedStyleSheets.includes(dyed)) adopt(r);
    if (all) { all = false; stale = new Set(); alone = new Set(); todo = []; cut(); if (document.documentElement) collect(document.documentElement, todo); }
    for (const el of alone) if (el.isConnected) todo.push(el);
    alone = new Set();
    if (stale.size) { const add = []; for (const n of stale) if (n.isConnected) collect(n, add); stale = new Set(); todo.push(...add); }
    // In order, a slice at a time, so the top of the page is dressed first.
    try {
      if (todo.length) draw(); // the site's own changes start moving first
      if (still.disabled && todo.length <= 400) batch([...new Set(todo.splice(0))], true);
      else if (todo.length) {
        still.disabled = false;
        while (todo.length && now() - began < BUDGET) batch([...new Set(todo.splice(0, 800))]);
        if (!todo.length) { draw(); still.disabled = true; } // each switch styles the whole page
      }
    } catch (e) { stop(); throw e; } // half a theme is worse than none
    watch.takeRecords(); // our own changes aren't news
    // A page that changes something each time we do would keep both busy forever.
    restUntil = first ? 0 : now() + (answered > 20 && !todo.length ? 500 : Math.min(1000, 5 * (now() - began)));
    if (todo.length) queue(); else first = false;
  };
  const BUDGET = 40;
  let first = true, turn = 0;
  const queue = () => {
    if (queued || stopped) return;
    queued = true;
    const mine = ++turn; // one of the two below comes too late: it mustn't start the next run
    const go = () => { if (queued && mine === turn) run(); };
    const rest = Math.max(0, restUntil - now());
    if (rest > 8) setTimeout(() => requestAnimationFrame(go), rest); else requestAnimationFrame(go);
    setTimeout(go, rest + 250); // for windows that aren't drawn
  };
  const OBSERVE = { childList: true, characterData: true, subtree: true, attributes: true, attributeFilter: ['class', 'style', 'hidden', 'open', 'data-theme', 'aria-expanded', 'aria-selected', 'contenteditable', 'type', 'autocomplete', 'placeholder', 'name', 'id'] };
  // Words that come to something that had none when it was read.
  const wrote = (text) => {
    const root = text.parentNode, el = root instanceof ShadowRoot ? root.host : root;
    if (el?.nodeType === 1 && !worded.has(el) && text.data.trim() && !editing(el)) alone.add(el);
  };
  const watch = new MutationObserver((records) => {
    for (const r of records) { if (r.type === 'attributes') { stale.add(r.target); reworded(r.target, false); } else if (r.type === 'characterData') { wrote(r.target); reworded(r.target, true); } else { reworded(r.target, true); for (const n of r.addedNodes) if (n.nodeType === 1) stale.add(n); else if (n.nodeType === 3) wrote(n); for (const n of r.removedNodes) if (n.nodeType === 1) { gone.add(n); if (n.matches('link, style')) all = true; } } }
    if (stale.size || alone.size || gone.size || all || !document.adoptedStyleSheets.includes(dyed)) queue();
  });
  // Styles that arrive or change later mean every colour has to be read again.
  const restyled = () => { all = true; queue(); };
  const loaded = (e) => {
    if (e.target.nodeType !== 1) return;
    if (e.target.matches('link, style')) restyled();
    // A photo may have had no size until now: read again what lies over it.
    if (e.target.matches('img')) for (let n = e.target, i = 0; n?.parentNode && i < 5; n = n.parentElement, i++) {
      const near = n.parentNode.children;
      if (near.length > 1 && near.length <= 30) for (const o of near) if (o !== n && !o.matches(SKIP) && (stacked(o)[0] || stacked(n)[0])) again([o], 400);
    }
  };
  // The pieces are cut to fit the window.
  let fitting;
  const resized = () => { clearTimeout(fitting); fitting = setTimeout(restyled, 250); };
  const dark = matchMedia('(prefers-color-scheme: dark)');
  const settle = (e) => { if (/color|background/.test(e.propertyName) && e.target.nodeType === 1) { stale.add(e.target); queue(); } };

  // A strict site's own rules (CSP) also block our pictures. Plain gradients
  // load nothing, so the wool is drawn with those there.
  const plain = (e) => {
    if (!e.isTrusted || e.effectiveDirective !== 'img-src' || e.blockedURI !== 'data' || fixed.plain) return;
    fixed.plain = true;
    jobs.length = 0;
    // Where two stripes cross they add up, and must stay within `TILE`.
    const image = (light, deep) => [60, -60].map((a) => `linear-gradient(${a}deg, transparent 33%, rgb(255 250 240 / ${light}) 35% 40%, rgb(38 22 14 / ${deep}) 41% 48%, transparent 49%)`).join(', ');
    fixed.cssRules[0].insertRule(`:root, :host { --mk: ${image(0.08, 0.2)}; --mks: 12px 8px; --mf: ${image(0.035, 0.05)}; --mfs: 8px 5px;
      --mr: repeating-linear-gradient(90deg, rgb(38 22 14 / .26) 0 2px, transparent 4px 9px, rgb(38 22 14 / .26) 12px); --mrs: auto; --mbl: normal }`, fixed.cssRules[0].cssRules.length);
    fixed.cssRules[0].insertRule(`${Y('chunky')} { background-position: 0 0, 6px 0 !important } `, fixed.cssRules[0].cssRules.length);
  };

  // ---- On and off ----
  const stop = () => {
    stopped = true;
    hurry?.();
    watch.disconnect();
    document.removeEventListener('transitionend', settle, true);
    document.removeEventListener('securitypolicyviolation', plain);
    removeEventListener('load', restyled);
    document.removeEventListener('DOMContentLoaded', restyled);
    dark.removeEventListener('change', restyled);
    removeEventListener('resize', resized);
    nearby.disconnect(); sized.disconnect(); jobs.length = 0;
    for (const el of marked) el.removeAttribute(MARK);
    for (const r of roots) { bare(r); for (const el of r.querySelectorAll(`[${MARK}]`)) el.removeAttribute(MARK); } // the page's own copies too
    state.sheets.splice(0, state.sheets.length, ...state.sheets.filter((s) => s !== fixed && s !== dyed));
  };
  try {
    document.addEventListener('securitypolicyviolation', plain);
    state.sheets.push(fixed, dyed);
    adopt(document);
    listen(document, true);
    addEventListener('load', restyled);
    document.addEventListener('DOMContentLoaded', restyled);
    dark.addEventListener('change', restyled);
    addEventListener('resize', resized);
    watch.observe(document, OBSERVE);
    document.addEventListener('transitionend', settle, true);
    const dress = () => { knitted(4, 3); knitted(3, 2.5); if (document.documentElement) { all = true; run(); } };
    if (watching()) make(() => { try { dress(); } catch (e) { stop(); throw e; } }); else dress();
  } catch (e) { stop(); throw e; } // half a theme is worse than none
  return { stop, get on() { return !stopped; }, get uncut() { return uncut; } };
}
