// "Sweater": the page as if knitted. A theme that ships inside Morph
// (docs in lab/sweater-mode/FINDING.md). An agent or a page can only name it.
// Runs in Morph's isolated world and is started and stopped by lens.js.
//
// Every surface keeps its own colour, dyed as wool, under see-through tiles;
// light stays light and dark stays dark. Each element gets a few marks
// (data-morph-yarn), and the look is all in the sheets here, so taking the
// sheets and marks away gives back the original.
(state, assets) => {
  const MARK = 'data-morph-yarn';
  const now = () => performance.now();

  // ---- Colour ----
  let paint;
  const seen = new Map();
  const rgba = (c) => {
    let v = seen.get(c);
    if (v) return v;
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
  const mix = (top, under, a) => top.map((v, i) => Math.round(v * a + under[i] * (1 - a)));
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
  // for text (measured by lab/sweater-mode/tools/check.mjs).
  const TILE = { chunky: [0.25, 0.32], fine: [0.13, 0.2], rib: [0.35, 0.34], btn: [0.13, 0.22], none: [0, 0] };
  const shaded = (c, tile, lighter) => (lighter ? mix([255, 250, 240], c, TILE[tile][1]) : mix([38, 22, 14], c, TILE[tile][0]));
  const CREAM = [255, 252, 245], BARK = [30, 18, 12];
  // Wool that text of that kind (lighter or darker than it) can be read on.
  const carry = (c, tile, lighter) => {
    let [L, C, h] = toLch(c), out = c;
    for (let i = 0; i < 40 && ratio(lighter ? CREAM : BARK, shaded(out, tile, lighter)) < 4.75; i++) { L += lighter ? -0.015 : 0.015; C *= 0.997; out = toRgb([L, C, h]); }
    return out;
  };
  // Thread for text: the same hue, readable on that wool. It stays lighter
  // or darker than what's behind it, as it was.
  const ink = (c, on, tile = 'none', lighter = lum(c) > lum(on), least = 4.6) => {
    const bg = shaded(on, tile, lighter);
    let [L, C, h] = toLch(c);
    if (C < 0.03) [C, h] = lighter ? [0.025, WARM] : [0.03, 0.9]; else C = Math.min(C, 0.14);
    L = lighter ? Math.min(0.95, L) : Math.max(0.27, L);
    let out = toRgb([L, C, h]);
    for (let i = 0; i < 45 && ratio(out, bg) < least; i++) { L += lighter ? 0.02 : -0.02; if (L < 0 || L > 1) break; out = toRgb([L, C, h]); }
    if (ratio(out, bg) >= least) return out;
    return ratio(CREAM, shaded(on, tile, true)) > ratio(BARK, shaded(on, tile, false)) ? CREAM : BARK;
  };
  // For headings that had no colour of their own.
  const YARNS = [[155, 47, 54], [38, 92, 78], [43, 74, 121]];

  // ---- Sheets ----
  const url = (name) => `url("data:image/webp;base64,${assets[name]}")`;
  const Y = (t) => `[${MARK}~="${t}"]`;
  const fixed = new CSSStyleSheet(), dyed = new CSSStyleSheet();
  dyed.replaceSync('@layer morph-theme {}');
  fixed.replaceSync(`@layer morph-theme {
    :root { --mk: ${url('knit')}; --mf: ${url('fine')}; --mr: ${url('rib')}; --mp: ${url('pin')}; --mi: ${url('isle')};
      scrollbar-color: #9b2f36 #e6d8c0 !important; }
    :host { --mk: ${url('knit')}; --mf: ${url('fine')}; --mr: ${url('rib')}; --mp: ${url('pin')}; }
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
    ${Y('pic')} { outline: 2px dashed rgb(255 250 240 / .85) !important; outline-offset: -6px !important; box-shadow: 0 2px 7px rgb(38 22 14 / .45) !important }
    ${Y('pin')} { border: 0 solid transparent !important; border-image: var(--mp) 28 / 20px / 9px round !important }
    ${Y('hr')} { height: 14px !important; border: 0 !important; opacity: 1 !important; background: var(--mi) 0 50% / auto 14px repeat-x !important }
    ${Y('head')} { font-family: "Morph Stitch", ui-rounded, sans-serif !important; font-weight: 400 !important; font-style: normal !important; font-synthesis: none !important; letter-spacing: -.02em !important; text-underline-offset: .22em !important;
      text-shadow: 0 1px 1px rgb(38 22 14 / .22) !important }
    ${Y('snug')} { font-size: calc(var(--msize) * .84) !important; letter-spacing: -.04em !important }
    a { text-decoration-style: dashed !important; text-decoration-thickness: 1.5px }
    input:not([type="password" i]), progress { accent-color: #9b2f36 }
    :is(a, button, input, select, textarea, summary, [tabindex]:not([tabindex="-1"]), [contenteditable]):focus-visible { outline: 3px solid #1d5fc4 !important; outline-offset: 2px !important; box-shadow: 0 0 0 2px #fff8ea, 0 0 0 6px #fff8ea !important }
  }`);
  const layer = dyed.cssRules[0];
  const tokens = new Map();
  const token = (kind, value, body, part = '') => {
    const key = kind + value;
    let t = tokens.get(key);
    if (!t) {
      t = `${kind}${tokens.size}`;
      tokens.set(key, t);
      layer.insertRule(`${Y(t)}${part} { ${body} }`, layer.cssRules.length);
    }
    return t;
  };

  // ---- What each element is ----
  const SKIP = 'script, style, link, meta, title, head, noscript, template, br, wbr, source, track, param, option, optgroup, svg *, math *';
  // Private fields and other sites' frames are left exactly as they are.
  const CLEAR = 'input[type="password" i], input[autocomplete*="cc-" i], input[autocomplete*="password" i], input[autocomplete*="one-time" i], iframe, object, embed';
  const BUTTON = 'button, [role="button" i], input[type="submit" i], input[type="button" i], input[type="reset" i], a, summary';
  const FIELD = 'input:not([type="submit" i], [type="button" i], [type="reset" i], [type="checkbox" i], [type="radio" i], [type="range" i], [type="color" i], [type="file" i], [type="image" i], [type="hidden" i]), textarea, select';
  const HEADING = 'h1, h2, h3, h4, [role="heading" i]';
  const STITCHABLE = /^[\u0000-\u024f\u0400-\u045f\u0490\u0491\u2010-\u2026\u2030-\u203a\u20ac\u2122\s]*$/;
  const surfaces = new WeakMap(); // element -> { was, now }: the colour behind its content
  const flatParent = (n) => n.assignedSlot ?? n.parentElement ?? (n.getRootNode() instanceof ShadowRoot ? n.getRootNode().host : null);
  const canvasColor = () => (matchMedia('(prefers-color-scheme: dark)').matches && /dark/.test(getComputedStyle(document.documentElement).colorScheme) ? [18, 18, 18] : [255, 255, 255]);
  const surface = (el) => {
    for (let n = el; n; n = flatParent(n)) { const s = surfaces.get(n); if (s) return s; }
    const c = canvasColor();
    return { was: c, now: wool(c), tile: 'chunky' };
  };
  const EDGE = 'header, footer, nav, [role="banner" i], [role="contentinfo" i], [role="navigation" i]';
  // The colour the site uses most for its links; denim if it has none.
  let hue = null;
  const siteHue = () => {
    const votes = new Map();
    for (const a of [...document.links].slice(0, 200)) { const [, C, h] = toLch(rgba(getComputedStyle(a).color)); if (C > 0.05) { const k = Math.round(h * 4) / 4; votes.set(k, (votes.get(k) ?? 0) + 1); } }
    return [...votes].sort((a, b) => b[1] - a[1])[0]?.[0] ?? 4.45;
  };
  // Fades and strips that a site draws around an element.
  const COLORS = /(?:rgba?|color|oklch|oklab|lab|lch)\([^()]*\)/g;
  const around = (el, which) => {
    const s = getComputedStyle(el, which);
    if (s.content === 'none' || s.content === 'normal' || s.display === 'none') return null;
    const image = s.backgroundImage, flat = rgba(s.backgroundColor);
    const dye = (c) => { const v = rgba(c); return v[3] === 0 ? c : `rgb(${wool(v.slice(0, 3)).join(' ')} / ${v[3]})`; };
    let body = '';
    if (flat[3] > 0.5 && (parseFloat(s.width) > 24 || parseFloat(s.height) > 24)) body += `background-color: ${dye(s.backgroundColor)} !important;`;
    if (/gradient\(/.test(image) && !/url\(/.test(image)) body += `background-image: ${image.replace(COLORS, dye)} !important;`;
    return body && token(which === '::before' ? 'pb' : 'pa', body, body, which);
  };
  const ownText = (el) => { let t = ''; for (let n = el.firstChild; n; n = n.nextSibling) if (n.nodeType === 3) t += n.data; return t.trim(); };

  // Reads only; returns the marks.
  const look = (el, heads) => {
    if (el.matches(SKIP) || el.matches(CLEAR)) return null;
    const s = getComputedStyle(el);
    if (s.display === 'none') return null;
    const marks = [], root = el === document.documentElement, body = el === document.body;
    const outer = surface(flatParent(el));
    let bg = rgba(s.backgroundColor), here = outer;
    const image = s.backgroundImage, gradient = /gradient\(/.test(image) && !/url\(/.test(image);
    if (gradient && bg[3] < 0.5) { const c = /(?:rgba?|color|oklch|oklab|lab|lch)\([^()]*\)/.exec(image); if (c) bg = rgba(c[0]); }
    if (root && bg[3] < 0.5 && rgba(getComputedStyle(document.body ?? el).backgroundColor)[3] < 0.5) bg = [...canvasColor(), 1];
    const picture = image !== 'none' && !gradient;
    const button = el.matches(BUTTON), field = el.matches(FIELD);
    const textClip = s.webkitBackgroundClip === 'text' || s.backgroundClip === 'text';
    const media = el.matches('img, video, picture, canvas, svg');
    let box;
    const rect = () => (box ??= el.getBoundingClientRect());
    if (bg[3] >= 0.5 && !textClip && !media) {
      const was = mix(bg.slice(0, 3), outer.was, bg[3]), edge = el.matches(EDGE) && rect().width > innerWidth * 0.6 && rect().height < 700;
      let to = wool(was);
      // A white header or footer is a collar or a hem in the site's own hue.
      const [L, C] = toLch(was);
      if (edge && C < 0.03 && L > 0.9) to = toRgb([0.885, 0.05, hue ??= siteHue()]);
      const r = rect(), tag = el.localName;
      const isButton = button && r.height >= 18 && r.height <= 90 && r.width <= 520 && (tag !== 'a' || s.display !== 'inline');
      const tile = picture || field ? 'none' : isButton ? 'btn' : root || body ? 'chunky' : r.height < 14 || r.width < 14 ? 'none' : edge ? 'rib'
        : r.width > innerWidth * 0.95 || (ratio(to, outer.now) > 1.6 && r.height > 60) ? 'chunky' : 'fine';
      to = carry(to, tile, lum(rgba(s.color)) > lum(was));
      here = { was, now: to, tile };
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
    } else if (picture && !media) {
      surfaces.set(el, here = { ...outer, picture: rect().width > 80 });
    } else surfaces.delete(el);

    const lined = !media && el.localName !== 'hr' && ['Top', 'Right', 'Bottom', 'Left'].some((side) => s[`border${side}Style`] === 'solid' && parseFloat(s[`border${side}Width`]) >= 1);
    if (lined && Math.max(rect().width, rect().height) >= 30) for (const [side, t] of [['Top', 'bt'], ['Right', 'br'], ['Bottom', 'bb'], ['Left', 'bl']]) {
      if (s[`border${side}Style`] !== 'solid' || !(parseFloat(s[`border${side}Width`]) >= 1)) continue;
      const c = rgba(s[`border${side}Color`]);
      if (c[3] < 0.15) continue;
      const to = ink(mix(c.slice(0, 3), outer.was, c[3]), outer.now, outer.tile, undefined, field ? 3.1 : 2);
      marks.push(t, token('b', side + to.join(), `border-${side.toLowerCase()}-color: ${css(to)} !important`));
    }

    if (el.matches('img, video')) {
      const r = rect();
      if (r.width >= 72 && r.height >= 56 && r.width < innerWidth * 0.98) {
        marks.push('pic');
        if (parseFloat(s.borderTopWidth) === 0 && s.objectFit !== 'none' && parseFloat(s.borderRadius) < 40) marks.push('pin');
      }
    }
    if (el.localName === 'hr' && s.display === 'block' && !el.firstChild) marks.push('hr', token('m', s.marginTop + s.marginBottom, ['Top', 'Bottom'].map((k) => `margin-${k.toLowerCase()}: ${Math.max(0, parseFloat(s[`margin${k}`]) - 6)}px !important`).join('; ')));

    if (!media && !field) for (const which of ['::before', '::after']) { const t = around(el, which); if (t) marks.push(t); }

    const text = field || el.matches('input') ? 'x' : ownText(el);
    if (text && !here.picture && !textClip) {
      const c = rgba(s.color);
      if (c[3] > 0.3) {
        const was = mix(c.slice(0, 3), here.was, c[3]);
        // Text that couldn't be seen must stay that way: it's a common way
        // to plant instructions.
        let to = ratio(was, here.was) < 1.15 ? here.now : ink(was, here.now, here.tile, lum(was) > lum(here.was));
        const size = parseFloat(s.fontSize), heading = el.closest(HEADING);
        if (heading && size >= 19 && to !== here.now && !marks.includes('btn') && STITCHABLE.test(text) && !/icon|symbol|awesome|glyph|mono|code/i.test(s.fontFamily)) {
          if (toLch(was)[1] < 0.03 && !el.closest('a')) to = ink(YARNS[(+heading.localName[1] || 2) % 3], here.now, here.tile, lum(was) > lum(here.was));
          marks.push('head');
          if (s.lineHeight === 'normal') { // the new font mustn't make taller lines
            const g = document.createRange(); g.selectNodeContents(el);
            const line = g.getClientRects()[0]?.height;
            if (line) marks.push(token('n', line, `line-height: ${line}px !important`));
          }
          let block = el;
          while (getComputedStyle(block).display === 'inline' && block.parentElement) block = block.parentElement;
          heads.push([el, block, block.getBoundingClientRect().height, size]);
        }
        marks.push(token('i', to.join(), `color: ${css(to)} !important; -webkit-text-fill-color: ${css(to)} !important`));
      }
    }
    return marks.length ? marks.join(' ') : null;
  };

  // ---- Following the page ----
  let stopped = false, queued = false, restUntil = 0;
  let todo = [], stale = new Set();
  const roots = new Set([document]), marked = new Set();
  const collect = (from, out) => {
    if (from.nodeType === 1) out.push(from);
    if (from.nodeType === 1 && from.shadowRoot) enter(from.shadowRoot, out);
    for (const el of from.querySelectorAll?.('*') ?? []) { out.push(el); if (el.shadowRoot) enter(el.shadowRoot, out); }
  };
  const enter = (root, out) => {
    if (!roots.has(root)) {
      roots.add(root);
      root.adoptedStyleSheets = [...root.adoptedStyleSheets, fixed, dyed];
      watch.observe(root, OBSERVE);
    }
    collect(root, out);
  };
  const put = (el, marks) => {
    if (marks === null) { if (el.hasAttribute(MARK)) el.removeAttribute(MARK); } else if (el.getAttribute(MARK) !== marks) { el.setAttribute(MARK, marks); marked.add(el); }
  };
  const batch = (els) => {
    const heads = [];
    // The marks change what's read, so they go first.
    for (const el of els) if (el.hasAttribute(MARK)) el.removeAttribute(MARK);
    const out = els.map((el) => (el.isConnected ? look(el, heads) : null));
    els.forEach((el, i) => put(el, out[i]));
    // A stitched heading that no longer fits gets smaller stitches, then none.
    const wide = ([, block, h, size]) => block.getBoundingClientRect().height > h + size * 0.7 || (block.scrollWidth > block.clientWidth + 1 && block.clientWidth > 0);
    const tight = heads.filter(wide);
    for (const [el, , , size] of tight) put(el, `${el.getAttribute(MARK)} snug ${token('z', size, `--msize: ${size}px`)}`);
    for (const [el] of tight.filter(wide)) put(el, el.getAttribute(MARK).split(' ').filter((t) => t !== 'head' && t !== 'snug').join(' '));
  };
  const run = () => {
    queued = false;
    if (stopped) return;
    const began = now();
    if (stale.size) { const add = []; for (const n of stale) if (n.isConnected) collect(n, add); stale = new Set(); todo.push(...add); }
    // In order, a slice at a time, so the top of the page is dressed first.
    while (todo.length && now() - began < BUDGET) batch([...new Set(todo.splice(0, 800))]);
    watch.takeRecords(); // our own changes aren't news
    stats.passes++; stats.spent += now() - began; stats.longest = Math.max(stats.longest, now() - began);
    restUntil = first ? 0 : now() + Math.min(1000, 5 * (now() - began));
    if (todo.length) queue(); else first = false;
  };
  const BUDGET = 40;
  let first = true;
  const stats = { passes: 0, spent: 0, longest: 0 };
  const queue = () => {
    if (queued || stopped) return;
    queued = true;
    const go = () => { if (queued) run(); };
    const rest = Math.max(0, restUntil - now());
    if (rest > 8) setTimeout(() => requestAnimationFrame(go), rest); else requestAnimationFrame(go);
    setTimeout(go, rest + 250); // for windows that aren't drawn
  };
  const OBSERVE = { childList: true, subtree: true, attributes: true, attributeFilter: ['class', 'style', 'hidden', 'open', 'data-theme', 'aria-expanded', 'aria-selected'] };
  const watch = new MutationObserver((records) => {
    for (const r of records) { if (r.type === 'attributes') stale.add(r.target); else for (const n of r.addedNodes) if (n.nodeType === 1) stale.add(n); }
    if (stale.size) queue();
  });
  const settle = (e) => { if (/color|background/.test(e.propertyName) && e.target.nodeType === 1) { stale.add(e.target); queue(); } };

  // A strict site's own rules (CSP) also block our pictures. Plain gradients
  // load nothing, so the wool is drawn with those there.
  const plain = (e) => {
    if (e.effectiveDirective !== 'img-src' || e.blockedURI !== 'data' || fixed.plain) return;
    fixed.plain = true;
    const image = (k) => [60, -60].map((a) => `linear-gradient(${a}deg, transparent 33%, rgb(255 250 240 / ${k * 0.8}) 35% 40%, rgb(38 22 14 / ${k}) 41% 48%, transparent 49%)`).join(', ');
    fixed.cssRules[0].insertRule(`:root, :host { --mk: ${image(0.2)}; --mks: 12px 8px; --mf: ${image(0.1)}; --mfs: 8px 5px;
      --mr: repeating-linear-gradient(90deg, rgb(38 22 14 / .26) 0 2px, transparent 4px 9px, rgb(38 22 14 / .26) 12px); --mrs: auto; --mp: none;
      --mi: repeating-linear-gradient(90deg, #9b2f36 0 6px, #f1e6d2 6px 9px, #265c4e 9px 15px, #f1e6d2 15px 18px) }`, fixed.cssRules[0].cssRules.length);
    fixed.cssRules[0].insertRule(`${Y('chunky')} { background-position: 0 0, 6px 0 !important } `, fixed.cssRules[0].cssRules.length);
  };

  // ---- On and off ----
  document.addEventListener('securitypolicyviolation', plain);
  const face = new FontFace('Morph Stitch', Uint8Array.from(atob(assets.stitch), (c) => c.charCodeAt(0)));
  document.fonts.add(face);
  face.load().catch(() => {});
  state.sheets.push(fixed, dyed);
  document.adoptedStyleSheets = [...document.adoptedStyleSheets, fixed, dyed];
  watch.observe(document, OBSERVE);
  document.addEventListener('transitionend', settle, true);
  if (document.documentElement) { collect(document.documentElement, todo); run(); }

  return {
    stats,
    stop: () => {
      stopped = true;
      watch.disconnect();
      document.removeEventListener('transitionend', settle, true);
      document.removeEventListener('securitypolicyviolation', plain);
      document.fonts.delete(face);
      for (const el of marked) el.removeAttribute(MARK);
      for (const r of roots) if (r !== document) r.adoptedStyleSheets = [...r.adoptedStyleSheets].filter((s) => s !== fixed && s !== dyed);
    },
  };
}
