// "Sweater": the page as if knitted. A theme that ships inside Morph
// (docs/design/themes.md). An agent, a page or a kept file can only name it.
// Runs in Morph's isolated world and is started and stopped by lens.js.
//
// Every surface keeps its own colour, dyed as wool, under see-through tiles;
// light stays light and dark stays dark. Each element gets a few marks
// (data-morph-yarn), and the look is all in the sheets here, so taking the
// sheets and marks away gives back the original.
(state, assets) => {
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
  // for text (measured from pixels on branch lab/sweater-mode).
  const TILE = { chunky: [0.25, 0.32], fine: [0.13, 0.2], rib: [0.35, 0.34], btn: [0.13, 0.22], none: [0, 0] };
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
    :root, :host { --mks: 128px; --mfs: 96px; --mrs: 96px }
    ${Y('chunky')} { background-image: var(--mk) !important; background-size: var(--mks) !important; background-repeat: repeat !important; background-position: 0 0 !important; background-blend-mode: normal !important }
    ${Y('fine')} { background-image: var(--mf) !important; background-size: var(--mfs) !important; background-repeat: repeat !important; background-position: 0 0 !important; background-blend-mode: normal !important }
    ${Y('rib')} { background-image: var(--mr) !important; background-size: var(--mrs) !important; background-repeat: repeat !important; background-position: 0 0 !important; background-blend-mode: normal !important }
    ${Y('btn')} { background-image: var(--mf) !important; background-size: var(--mfs) !important; background-repeat: repeat !important; border-radius: max(8px, var(--mrad, 0px)) !important;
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
    ${Y('pic')} { outline: 2px dashed rgb(255 250 240 / .85) !important; outline-offset: -6px !important; box-shadow: 0 2px 7px rgb(38 22 14 / .45) !important }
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
    const c = canvasColor();
    return { was: c, now: wool(c), tile: 'chunky' };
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

  // Reads only; returns the marks.
  const look = (el) => {
    worded.add(el);
    if (el.matches(SKIP) || secret(el)) return null;
    const s = getComputedStyle(el);
    if (s.display === 'none') return null;
    refused = false;
    const shown = dim(el, s.opacity);
    const marks = [], root = el === document.documentElement, body = el === document.body;
    const outer = surface(flatParent(el));
    let bg = rgba(s.backgroundColor), here = outer;
    const image = s.backgroundImage, gradient = /gradient\(/.test(image) && !/url\(/.test(image);
    if (gradient && bg[3] < 0.5) { const c = /(?:rgba?|color|oklch|oklab|lab|lch)\([^()]*\)/.exec(image); if (c) bg = rgba(c[0]); }
    if (root && bg[3] < 0.5 && rgba(getComputedStyle(document.body ?? el).backgroundColor)[3] < 0.5) bg = [...canvasColor(), 1];
    const picture = image !== 'none' && !gradient;
    const button = el.matches(BUTTON), field = el.matches(FIELD) || el.isContentEditable === true;
    const textClip = s.webkitBackgroundClip === 'text' || s.backgroundClip === 'text';
    const media = el.matches('img, video, picture, canvas, svg');
    let box;
    const rect = () => (box ??= el.getBoundingClientRect());
    const behind = picture && !media && rect().width > 80 && photo(s, rect(), bg[3] >= 0.5);
    if (behind) surfaces.set(el, here = { ...outer, picture: true });
    else if (bg[3] >= 0.5 && !textClip && !media) {
      const was = mix(bg.slice(0, 3), outer.was, bg[3]), edge = el.matches(EDGE) && rect().width > innerWidth * 0.6 && rect().height < 700;
      let to = wool(was);
      // A white header or footer is a collar or a hem in the site's own hue.
      const [L, C] = toLch(was);
      if (edge && C < 0.03 && L > 0.9) to = toRgb([0.885, 0.05, hue ??= siteHue()]);
      const r = rect(), tag = el.localName;
      const isButton = button && r.height >= 18 && r.height <= 90 && r.width <= 520 && (tag !== 'a' || s.display !== 'inline');
      const tile = picture || field ? 'none' : isButton ? 'btn' : root || body ? 'chunky' : r.height < 14 || r.width < 14 ? 'none' : edge ? 'rib'
        : r.width > innerWidth * 0.95 || (ratio(to, outer.now) > 1.6 && r.height > 60) ? 'chunky' : 'fine';
      // A text colour that can't be read here isn't what's written here: a dark
      // menu whose links are light often leaves its own text black.
      const text = siteColor(el, s.color);
      to = carry(to, tile, ratio(text, was) < 2 ? lum(was) < 0.18 : lum(text) > lum(was));
      here = { was, now: to, tile, dim: shown, under: outer.now };
      surfaces.set(el, here);
      marks.push(token('s', to.join(), `background-color: ${css(to)} !important; --mw: ${css(to)}`));
      if (tile !== 'none') marks.push(tile);
      if (field) marks.push(token('f', '', 'background-image: none !important'));
      if (isButton && r.height >= 26 && r.width >= 40) marks.push('sewn');
      if (tile === 'chunky' || tile === 'fine') {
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
      const to = ink(mix(c.slice(0, 3), outer.was, c[3]), outer.now, outer.tile, undefined, field ? 3.1 : 2);
      marks.push(t, token('b', side + to.join(), `border-${side.toLowerCase()}-color: ${css(to)} !important`));
    }

    if (el.matches('img, video')) {
      const r = rect();
      if (r.width >= 72 && r.height >= 56 && r.width < innerWidth * 0.98) marks.push('pic');
    }

    if (!media && !field) for (const which of ['::before', '::after']) { const t = around(el, which); if (t) marks.push(t); }

    const loose = Math.min(1, shown / (here.dim ?? 1)), faded = shown < 0.99 ? [loose, shown / loose, here.under ?? here.now] : null;
    // Words made of a gradient: the same one, each colour readable here, but
    // for what couldn't be seen. Over a photo it's left as it is.
    if (textClip && gradient && !here.picture) {
      const fade = refade(image, (c) => { const v = rgba(c), was = mix(v, here.was, v[3]); return css(ratio(was, here.was) < 1.15 ? here.now : ink(was, here.now, here.tile, lum(was) > lum(here.was), 4.6, faded)); });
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
          const to = ink(was, here.now, here.tile, lum(was) > lum(here.was), 4.6, faded);
          marks.push(token('h', to.join(), `color: ${css(to)} !important; -webkit-text-fill-color: currentcolor !important; opacity: 1 !important`, '::placeholder'));
        }
      }
      const c = siteColor(el, s.color);
      if (c[3] > 0.3) {
        const was = mix(c.slice(0, 3), here.was, c[3]);
        // Text that couldn't be seen must stay that way: it's a common way
        // to plant instructions.
        const hidden = ratio(was, here.was) < 1.15, lighter = lum(was) > lum(here.was), own = +s.opacity;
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
    if (all) { all = false; stale = new Set(); alone = new Set(); todo = []; if (document.documentElement) collect(document.documentElement, todo); }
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
    for (const r of records) { if (r.type === 'attributes') stale.add(r.target); else if (r.type === 'characterData') wrote(r.target); else { for (const n of r.addedNodes) if (n.nodeType === 1) stale.add(n); else if (n.nodeType === 3) wrote(n); for (const n of r.removedNodes) if (n.nodeType === 1) { gone.add(n); if (n.matches('link, style')) all = true; } } }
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
  const dark = matchMedia('(prefers-color-scheme: dark)');
  const settle = (e) => { if (/color|background/.test(e.propertyName) && e.target.nodeType === 1) { stale.add(e.target); queue(); } };

  // A strict site's own rules (CSP) also block our pictures. Plain gradients
  // load nothing, so the wool is drawn with those there.
  const plain = (e) => {
    if (!e.isTrusted || e.effectiveDirective !== 'img-src' || e.blockedURI !== 'data' || fixed.plain) return;
    fixed.plain = true;
    const image = (k) => [60, -60].map((a) => `linear-gradient(${a}deg, transparent 33%, rgb(255 250 240 / ${k * 0.8}) 35% 40%, rgb(38 22 14 / ${k}) 41% 48%, transparent 49%)`).join(', ');
    fixed.cssRules[0].insertRule(`:root, :host { --mk: ${image(0.2)}; --mks: 12px 8px; --mf: ${image(0.1)}; --mfs: 8px 5px;
      --mr: repeating-linear-gradient(90deg, rgb(38 22 14 / .26) 0 2px, transparent 4px 9px, rgb(38 22 14 / .26) 12px); --mrs: auto }`, fixed.cssRules[0].cssRules.length);
    fixed.cssRules[0].insertRule(`${Y('chunky')} { background-position: 0 0, 6px 0 !important } `, fixed.cssRules[0].cssRules.length);
  };

  // ---- On and off ----
  const stop = () => {
    stopped = true;
    watch.disconnect();
    document.removeEventListener('transitionend', settle, true);
    document.removeEventListener('securitypolicyviolation', plain);
    removeEventListener('load', restyled);
    dark.removeEventListener('change', restyled);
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
    dark.addEventListener('change', restyled);
    watch.observe(document, OBSERVE);
    document.addEventListener('transitionend', settle, true);
    if (document.documentElement) { collect(document.documentElement, todo); run(); }
  } catch (e) { stop(); throw e; } // half a theme is worse than none
  return { stop, get on() { return !stopped; } };
}
