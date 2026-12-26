// Applies and undoes lenses. Runs in Morph's isolated world, so the page can't
// call or patch it; a lens itself is only data (docs/design/lenses.md).
// `refs` are the elements for changes that named a snapshot ref.
(payload, ...refs) => {
  const state = (globalThis.__morphLens ??= { sheets: [], undo: [], active: false, planted: new Set(), calls: [], kept: null, theirs: new Set(), marked: new Set(), theme: null });
  const MAX = 1000;
  // Things a person acts on. A lens must not change what one says it does.
  const CONTROL = 'a, area, button, input, select, textarea, option, optgroup, label, legend, summary, output, meter, progress, [contenteditable]:not([contenteditable="false"]), '
    + ['button', 'link', 'menuitem', 'menuitemcheckbox', 'menuitemradio', 'tab', 'checkbox', 'switch', 'radio', 'option', 'textbox', 'searchbox', 'combobox', 'slider', 'spinbutton'].map((r) => `[role="${r}" i]`).join(', ');

  // Up one step as the page is drawn: through slots and out of shadow roots.
  const flatParent = (n) => n.assignedSlot ?? n.parentElement ?? (n.getRootNode() instanceof ShadowRoot ? n.getRootNode().host : null);
  const inControl = (el) => { for (let n = el; n; n = flatParent(n)) if (n.matches(CONTROL)) return true; return false; };
  // Is there a control in here, web components included?
  const holdsControl = (root) => !!root.querySelector(CONTROL) || [root, ...root.querySelectorAll('*')].some((e) => e.shadowRoot && holdsControl(e.shadowRoot));
  // Would something put in here be drawn inside a control?
  const slotsIntoControl = (el) => [...(el.shadowRoot?.querySelectorAll('slot') ?? [])].some(inControl);

  // Tells the window (crates/shell/src/lenses.rs) what to say about this page.
  // It waits in this script world for the next thing to be said.
  const report = (counts = {}) => {
    const says = (globalThis.__morphSays ??= { n: 0 });
    says.n++;
    says.last = { site: location.host, on: state.active, kept: !!state.fromFile, again: !!state.shelved, ...counts };
    says.wake?.();
  };

  // Meant for one site, and this page took its place meanwhile.
  if (payload.site != null && payload.site !== location.host) return { error: 'The page changed meanwhile.' };

  // Asked of the page, not remembered: Back can bring a remixed page back.
  if (payload.active) return state.active;
  // What made this page look like this, for keeping it.
  if (payload.calls) return { site: /^https?:$/.test(location.protocol) ? location.host : '', calls: state.calls };

  // All of it at once, for the iPhone app.
  if (payload.state) {
    const { total = null, matched = null } = globalThis.__morphSays?.last ?? {};
    return { site: /^https?:$/.test(location.protocol) ? location.host : '', on: state.active, again: !!state.shelved, calls: state.active ? state.calls : state.shelved ?? [], total, matched };
  }

  const undoTo = (mark) => {
    let lost = 0;
    while (state.undo.length > mark) {
      // The page may have rearranged itself: one step failing mustn't stop the rest.
      try { if (state.undo.pop()() === false) lost++; } catch { lost++; }
    }
    return lost;
  };

  // ---- What a person can see ----

  // Any CSS colour as [r, g, b, a], by painting it.
  let canvas;
  const seenColors = new Map();
  const rgba = (c) => {
    if (!seenColors.has(c)) {
      const paint = canvas ??= new OffscreenCanvas(1, 1).getContext('2d', { willReadFrequently: true });
      paint.clearRect(0, 0, 1, 1); paint.fillStyle = '#000'; paint.fillStyle = c; paint.fillRect(0, 0, 1, 1);
      const [r, g, b, a] = paint.getImageData(0, 0, 1, 1).data;
      seenColors.set(c, [r, g, b, a / 255]);
    }
    return seenColors.get(c);
  };
  const over = (top, under) => top.slice(0, 3).map((v, i) => v * top[3] + under[i] * (1 - top[3]));
  // The colour behind an element, or null if a picture or gradient is there.
  const behind = (el) => {
    const layers = [];
    for (let n = el; n; n = flatParent(n)) {
      const s = getComputedStyle(n);
      if (s.backgroundImage !== 'none') return null;
      const c = rgba(s.backgroundColor);
      if (c[3] > 0) layers.push(c);
      if (c[3] === 1) break;
    }
    return layers.reduceRight((under, top) => over(top, under), [255, 255, 255]);
  };
  // WCAG contrast of an element's text, 1 to 21; null if it can't be told.
  const contrast = (el) => {
    const bg = behind(el);
    if (!bg) return null;
    const lum = (c) => { const [r, g, b] = c.map((v) => { v /= 255; return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }); return 0.2126 * r + 0.7152 * g + 0.0722 * b; };
    const [a, b] = [lum(over(rgba(getComputedStyle(el).color), bg)), lum(bg)].sort((x, y) => y - x);
    return (a + 0.05) / (b + 0.05);
  };
  // Text on the page, open web components included. More than LIMIT is more
  // than we check: see `revealed`.
  const LIMIT = 20000;
  const textNodes = (root = document.body, out = []) => {
    const w = document.createTreeWalker(root, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT);
    for (let n = w.currentNode; n && out.length <= LIMIT; n = w.nextNode()) {
      if (n.nodeType === Node.TEXT_NODE) { if (n.data.trim() && !n.parentElement?.closest('script, style, noscript, template')) out.push(n); }
      else if (n.shadowRoot) textNodes(n.shadowRoot, out);
    }
    return out;
  };
  const px = (v) => parseFloat(v) || 0;
  const clipped = (s) => {
    const rect = /^rect\((.*)\)$/.exec(s.clip)?.[1].split(/[ ,]+/).map(px);
    if (rect?.length === 4 && (Math.abs(rect[2] - rect[0]) <= 1 || Math.abs(rect[1] - rect[3]) <= 1)) return true;
    return /^inset\(.*\b(50|100)%/.test(s.clipPath) || /^(circle|ellipse)\(0(px|%)?[ )]/.test(s.clipPath);
  };
  const elements = (root = document.body, out = []) => {
    for (const el of root.querySelectorAll('*')) {
      if (out.length > LIMIT) break;
      out.push(el);
      if (el.shadowRoot) elements(el.shadowRoot, out);
    }
    return out;
  };
  // Is this element's box on the page? Ones that speak for themselves get the
  // full check.
  const shown = (el) => {
    if (!el.checkVisibility({ visibilityProperty: true, opacityProperty: true })) return false;
    if (!el.matches('[alt], [aria-label], [title], [placeholder], img, svg, input, select, textarea, button')) return true;
    const r = el.getBoundingClientRect();
    if (r.width < 1 || r.height < 1 || r.right + scrollX <= 0 || r.bottom + scrollY <= 0) return false;
    return unclipped(el);
  };
  // Nothing around it makes it vanish.
  const unclipped = (el) => {
    for (let n = el; n; n = flatParent(n)) {
      const s = getComputedStyle(n);
      if (parseFloat(s.opacity) < 0.05 || clipped(s)) return false;
      if (/hidden|clip/.test(s.overflow)) { const b = n.getBoundingClientRect(); if (b.width <= 1 || b.height <= 1) return false; }
    }
    return true;
  };
  // Could a person see this text at all? The same rules as hidden.rs.
  const seen = (node) => {
    const el = node.parentElement ?? node.getRootNode().host;
    if (!el?.checkVisibility({ visibilityProperty: true })) return false;
    const range = document.createRange(); range.selectNodeContents(node);
    const r = range.getBoundingClientRect();
    if (r.width < 1 || r.height < 1 || r.right + scrollX <= 0 || r.bottom + scrollY <= 0 || px(getComputedStyle(el).fontSize) < 1) return false;
    if (!unclipped(el)) return false;
    if (rgba(getComputedStyle(el).color)[3] < 0.05) return false;
    const c = contrast(el);
    return c === null || c > 1.1;
  };

  // Colours that fade in would still read as the old ones.
  const settled = (measure) => {
    const still = new CSSStyleSheet();
    still.replaceSync('*, *::before, *::after { transition: none !important }');
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, still];
    try { return measure(); } finally {
      document.documentElement.getBoundingClientRect(); getComputedStyle(document.documentElement).color;
      document.adoptedStyleSheets = [...document.adoptedStyleSheets].filter((s) => s !== still);
    }
  };

  // Measure the page without the lens's styling (what it moved stays moved),
  // in one go, so nothing is drawn in between.
  const unstyled = (measure) => settled(() => {
    if (!state.sheets.length) return measure();
    // A shorter page pulls the scroll position up, and a rule that goes away
    // restarts its animation: remember both.
    const scrolled = [document.scrollingElement, ...elements()].filter((el) => el && (el.scrollTop || el.scrollLeft)).map((el) => [el, el.scrollLeft, el.scrollTop]);
    const key = (a) => [a.animationName, a.effect?.pseudoElement ?? ''].join('|');
    const running = document.getAnimations().filter((a) => a instanceof CSSAnimation && a.effect?.target).map((a) => [a.effect.target, key(a), a.currentTime, a]);
    for (const s of state.sheets) s.disabled = true;
    try { return measure(); } finally {
      for (const s of state.sheets) s.disabled = false;
      // Put styles back while transitions are still off.
      for (const el of elements()) getComputedStyle(el).color;
      for (const [el, left, top] of scrolled) if (el.scrollLeft !== left || el.scrollTop !== top) el.scrollTo({ left, top, behavior: 'instant' });
      if (running.length) {
        const now = document.getAnimations().filter((a) => a instanceof CSSAnimation);
        for (const [target, k, time, before] of running) {
          const again = now.find((a) => a !== before && a.effect?.target === target && key(a) === k);
          if (again && !now.includes(before)) again.currentTime = time;
        }
      }
    }
  });
  // Text and elements a person can't see right now, or null if there are too
  // many to check. Closed web components count by the element they're in.
  const unseen = () => {
    const [texts, els] = [textNodes(), elements()];
    if (texts.length > LIMIT || els.length > LIMIT) return null;
    return [...texts.filter((n) => !seen(n)), ...els.filter((el) => !shown(el))];
  };
  // Brought into view by a change, itself or something it's in.
  const planted = (n) => {
    if (!state.planted.size) return false;
    for (let p = n; p; p = p.nodeType === Node.TEXT_NODE ? p.parentElement ?? p.getRootNode().host : flatParent(p)) if (state.planted.has(p)) return true;
    return false;
  };

  // Text that's on the page only because of the lens: invisible text is a
  // common way to plant instructions. `refs` is text in closed web components,
  // which only Chromium can find. Returns null if there's too much to check;
  // the snapshot then treats all text as hidden.
  if (payload.revealed) {
    if (!state.active) return [];
    if (state.flood) return null;
    const host = (n) => n.parentElement ?? n.getRootNode().host;
    const now = settled(() => [...textNodes(), ...refs].filter((n) => host(n)?.checkVisibility({ visibilityProperty: true })));
    // Elements too: a heading, a link or a picture's description says as much
    // as text. (Those hidden by colour are found by their text.)
    const boxes = settled(() => elements().filter(shown));
    if (now.length > LIMIT || boxes.length > LIMIT) return null;
    const off = unstyled(() => new Set([...now.filter((n) => !seen(n)), ...boxes.filter((el) => !shown(el))]));
    const on = settled(() => [...now.filter((n) => planted(n) || (off.has(n) && seen(n))), ...boxes.filter((el) => off.has(el) || planted(el))]);
    return on.length > 2000 ? null : on;
  }

  const takeOff = (shelve) => {
    const had = state.active;
    // "Show original" can be taken back, unless a change belonged to a ref.
    const calls = state.calls;
    state.shelved = shelve && had && !calls.some((c) => c.changes?.some((o) => o.ref)) ? calls : null;
    state.fromFile &&= !!state.shelved; // what comes next is another lens
    state.active = false;
    state.kept?.stop();
    state.kept = null;
    state.theme?.stop();
    state.theme = null;
    state.calls = [];
    document.adoptedStyleSheets = [...document.adoptedStyleSheets].filter((s) => !state.sheets.includes(s));
    state.sheets.length = 0;
    state.planted.clear();
    state.flood = false;
    report();
    return { had, lost: undoTo(0) };
  };
  if (payload.remove) return takeOff(payload.shelve);

  // A theme that ships inside Morph (THEMES in lib.rs). The payload only names
  // it: Morph put the code in this script world, where the page can't reach.
  // It takes itself off if it fails later on, and can then be put on again.
  const wear = (name) => { if (!state.theme?.on) state.theme = globalThis.__morphThemes[name](state); };

  const fail = (m) => { throw new Error(`lens: ${m}`); };
  const describe = (o) => `${o.do} ${o.ref ?? o.selector}${o.contains ? ` containing ${JSON.stringify(o.contains)}` : ''}`;
  // Whether a selector matched is told to the agent, so one that tests part
  // of an attribute can spell its value out letter by letter: a password, a
  // form token. Parts may be tested only on attributes that hold nothing
  // private; the rest take [name] or [name="exact"]; these few, nothing.
  const PRIVATE = /^(value|content|nonce|srcdoc|integrity)$/;
  const PUBLIC = /^(class|id|role|type|name|for|rel|lang|dir|alt|title|media|scope|headers|aria-.*)$/;
  const checkSelector = (text) => {
    // `text` comes from the CSS parser, so escapes are resolved and strings quoted.
    // In one pass, so an escaped quote in a name can't pass for a string.
    const bare = text.replace(/\\.|"(?:\\.|[^"\\])*"/gs, (m) => (m[0] === '"' ? '""' : '_'));
    for (const [, name, op] of bare.matchAll(/\[\s*(?:[\w*-]*\|(?!=))?([^\]~|^$*=\s]+)\s*([~|^$*]?=)?/g)) {
      const n = name.toLowerCase();
      if (PRIVATE.test(n)) fail(`selectors can't test the ${n} attribute: it can hold passwords and tokens`);
      if (op && op !== '=' && !PUBLIC.test(n)) fail(`selectors can test only the whole ${n} attribute, with [${n}="…"]`);
    }
    return text;
  };
  const parsed = (selector) => {
    const sheet = new CSSStyleSheet();
    try { sheet.insertRule(`${selector} {}`); } catch { fail(`not a valid selector: ${selector}`); }
    if (sheet.cssRules.length !== 1 || !(sheet.cssRules[0] instanceof CSSStyleRule)) fail(`not a valid selector: ${selector}`);
    return checkSelector(sheet.cssRules[0].selectorText);
  };
  const find = (selector) => [...document.querySelectorAll(parsed(selector))];
  const movable = (el) => el !== document.documentElement && el !== document.body && el !== document.head && !document.head?.contains(el);
  // `fresh` and `limit` are for kept lenses, which are matched over and over.
  const matches = (o, { fresh = null, limit = MAX } = {}) => {
    let els = o.ref ? [refs[o.refIndex]] : find(o.selector);
    if (fresh) els = els.filter(fresh);
    if (o.contains) { const c = o.contains.toLowerCase(); els = els.filter((e) => textNodes(e).filter((n) => !n.parentElement?.closest('textarea')).map((n) => n.data).join('').toLowerCase().includes(c)); }
    if (o.closest) { const c = parsed(o.closest); els = els.map((e) => e.closest(c)).filter(Boolean); }
    els = [...new Set(els)].filter((e) => e.isConnected && movable(e));
    if (els.some((e) => e.getRootNode() !== document)) fail(`${describe(o)}: parts of a web component can't be changed, only the whole of it`);
    if (els.length > limit) fail(`${describe(o)} matches ${els.length} elements; the limit is ${limit}`);
    return els;
  };

  // CSS could make a button say something else, or read the page out. So this
  // lists what's allowed, not what's forbidden: these kinds of rules, these
  // functions, and no way to add a single character of text.
  const known = (...names) => names.map((n) => globalThis[n]).filter(Boolean);
  const GROUPS = known('CSSMediaRule', 'CSSSupportsRule', 'CSSContainerRule', 'CSSScopeRule', 'CSSStartingStyleRule', 'CSSKeyframesRule');
  const DECLARATIONS = known('CSSStyleRule', 'CSSKeyframeRule', 'CSSNestedDeclarations');
  // Properties that can put words on the page take only these values.
  const PLAIN = {
    content: /^(none|normal|"")$/,
    'list-style-type': /^(none|disc|circle|square|disclosure-open|disclosure-closed)$/,
    'text-overflow': /^(clip|ellipsis)( (clip|ellipsis))?$/,
    'text-emphasis-style': /^(none|(filled|open)?( ?(dot|circle|double-circle|triangle|sesame))?)$/,
    'unicode-bidi': /^(normal|embed|isolate|plaintext)$/,
    all: /^$/,
  };
  const DEFAULTS = /^(initial|inherit|unset|revert|revert-layer)$/;
  // Counters spell words ("upper-alpha" is base 26), quotes and hyphens are
  // text, and a field sized to its content shows how long a password is.
  const REFUSED = /^(counter-|quotes$|(-webkit-)?hyphenate-character$|block-ellipsis$|(-webkit-)?line-clamp$|field-sizing$|src$|symbols$)/;
  const STRINGS = /^(font-family|font-feature-settings|font-variation-settings|font-language-override|grid-template-areas)$/;
  // Everything else a value may call. Not attr(), which reads the page; not
  // url() and friends, which load; nothing we haven't thought about.
  const FUNCTIONS = new Set(('var calc min max clamp round mod rem abs sign sin cos tan asin acos atan atan2 pow sqrt hypot log exp env '
    + 'rgb rgba hsl hsla hwb lab lch oklab oklch color color-mix light-dark '
    + 'linear-gradient radial-gradient conic-gradient repeating-linear-gradient repeating-radial-gradient repeating-conic-gradient '
    + 'repeat minmax fit-content cubic-bezier steps linear '
    + 'translate translatex translatey translatez translate3d rotate rotatex rotatey rotatez rotate3d scale scalex scaley scalez scale3d skew skewx skewy matrix matrix3d perspective '
    + 'blur brightness contrast drop-shadow grayscale hue-rotate invert opacity saturate sepia '
    + 'inset circle ellipse polygon rect xywh').split(' '));
  const checkStyle = (style) => {
    for (const p of style) {
      // Empty means var() in a shorthand: it could become anything.
      const v = style.getPropertyValue(p).trim();
      const name = p.replace(/^-webkit-(?=text-emphasis)/, '');
      if (REFUSED.test(p)) fail(`CSS may not use ${p}`);
      if (Object.hasOwn(PLAIN, name) && !PLAIN[name].test(v) && !DEFAULTS.test(v)) fail(`CSS may not add text: ${p} can't be ${v || 'var()'}`);
      if (/["']/.test(v) && !STRINGS.test(p) && !(p === 'content' && v === '""')) fail(`CSS may not add text: ${p} can't hold a string`);
    }
    // Checked as written, so a shorthand with var() can't hide one.
    const text = style.cssText;
    if (text.includes('\\')) fail('CSS may not use escapes in values');
    for (const [, f] of text.replace(/"[^"]*"|'[^']*'/g, '""').matchAll(/([^\s(),/*+"':;]*)\(/g)) {
      if (f && !FUNCTIONS.has(f.toLowerCase())) fail(`CSS may not use ${f}()`);
    }
  };
  // Returns the selectors that match nothing on the page right now.
  const checkSheet = (rules) => {
    const unmatched = [];
    for (const r of rules) {
      const is = (kinds) => kinds.some((k) => r instanceof k);
      if (!is(GROUPS) && !is(DECLARATIONS)) fail(`CSS may not use ${/^@[\w-]+/.exec(r.cssText)?.[0] ?? 'this kind of rule'}`);
      if (is(DECLARATIONS)) checkStyle(r.style);
      if (r.selectorText) checkSelector(r.selectorText);
      for (const s of [r.start, r.end]) if (s) checkSelector(s); // @scope
      if (r.cssRules?.length) unmatched.push(...checkSheet(r.cssRules));
      if (r instanceof CSSStyleRule && !(r.parentRule instanceof CSSStyleRule)) {
        // Pseudo-elements and states (":hover") match nothing when asked about.
        const plain = r.selectorText.replace(/::[\w-]+(\([^)]*\))?/g, '').replace(/:(hover|focus(-within|-visible)?|active|visited|link|before|after|first-line|first-letter)\b/g, '');
        try { if (plain.trim() && !document.querySelector(plain)) unmatched.push(r.selectorText); } catch { /* can't tell */ }
      }
    }
    return unmatched;
  };
  // Elements whose text names a control from elsewhere on the page.
  const labels = () => [...document.querySelectorAll('[aria-labelledby], [aria-describedby]')].filter((c) => c.matches(CONTROL))
    .flatMap((c) => `${c.getAttribute('aria-labelledby') ?? ''} ${c.getAttribute('aria-describedby') ?? ''}`.split(/\s+/)).filter(Boolean)
    .map((id) => document.getElementById(id)).filter(Boolean);

  // Morph's own rules, there as long as the lens is. Scripts and the head are
  // never on screen and can hold tokens, so a lens can't put them there, now
  // or later. An !important rule in a layer beats every unlayered one, and a
  // lens may not use layers.
  // Hiding is a marker and a rule, not inline style: under a strict CSP,
  // touching el.style wipes what the attribute held.
  const HIDE = 'data-morph-hide';
  // Not drawn until a kept lens has rewritten or moved it (see `keep`).
  const WAIT = 'data-morph-wait';
  const guard = () => {
    if (!state.guard) {
      state.guard = new CSSStyleSheet();
      state.guard.replaceSync(`@layer morph-guard { head, script, style, template, noscript, datalist, param, input[type="hidden" i], [${HIDE}] { display: none !important } [${WAIT}] { visibility: hidden !important } }`);
    }
    if (!document.adoptedStyleSheets.includes(state.guard)) {
      document.adoptedStyleSheets = [...document.adoptedStyleSheets, state.guard];
      state.sheets.push(state.guard);
    }
  };
  const hide = (els, o) => {
    const names = labels();
    if (els.some((el) => inControl(flatParent(el)) || names.some((n) => n.contains(el)))) fail(`${describe(o)} would change what a link, button or form field says; hide the whole control instead`);
    // An element can be hidden by an agent (`theirs`), a kept lens (`marked`)
    // or both, and shows again when neither wants it hidden.
    for (const el of els) {
      if (state.theirs.has(el)) continue;
      state.theirs.add(el);
      el.setAttribute(HIDE, '');
      state.undo.push(() => { state.theirs.delete(el); if (!state.marked.has(el)) el.removeAttribute(HIDE); return el.isConnected; });
    }
  };

  // moveBefore keeps iframes, videos and focus alive; insertBefore restarts them.
  const place = (parent, el, before) => {
    if (parent.moveBefore && el.isConnected && parent.isConnected) parent.moveBefore(el, before); else parent.insertBefore(el, before);
  };
  const move = (els, o) => {
    const target = find(o.target)[0] ?? fail(`move: nothing matches the target ${o.target}`);
    const inside = o.to === 'start' || o.to === 'end';
    const parent = inside ? target : target.parentNode;
    if (!movable(target) && !(inside && target === document.body)) fail(`move: ${o.target} can't be a target`);
    // Carry following siblings along, for sites that split one item over several.
    const groups = els.map((el) => { const g = [el]; for (let i = 0, n = el; i < (o.with_next ?? 0); i++) { n = n.nextElementSibling; if (!n) break; g.push(n); } return g; });
    const all = [...new Set(groups.flat())];
    const form = parent.closest?.('form') ?? null;
    const names = labels();
    const named = (el) => names.some((n) => n.contains(el));
    if (inControl(parent) || slotsIntoControl(parent) || named(parent) || all.some((el) => inControl(flatParent(el)) || named(el.parentNode))) fail('move: nothing can be moved into or out of a link, button or form field');
    for (const el of all) {
      if (el === target || el.contains(target)) fail('move: an element can\'t be moved relative to itself or into itself');
      if (el.closest('form') !== form && !el.matches('form')) fail('move: elements can\'t be moved into or out of a form');
      if (el.matches('form') && form) fail('move: a form can\'t be moved into another form');
    }
    let before = o.to === 'before' ? target : o.to === 'after' ? target.nextSibling : o.to === 'start' ? target.firstChild : null;
    while (before && all.includes(before)) before = before.nextSibling;
    for (const el of all) {
      const [from, next] = [el.parentNode, el.nextSibling];
      place(parent, el, before);
      state.undo.push(() => {
        if (!from.isConnected || !el.isConnected) return false;
        place(from, el, next && next.parentNode === from ? next : null);
        return !next || next.parentNode === from;
      });
    }
  };

  const text = (els, o) => {
    const names = labels();
    for (const el of els) {
      if (names.some((n) => n.contains(el) || el.contains(n))) fail(`text: ${describe(o)} names a link, button or form field`);
      if (inControl(el) || holdsControl(el)) fail(`text: ${describe(o)} would change what a link, button or form field says`);
      if (el.matches('script, style, noscript, template, iframe, svg, svg *')) fail(`text: ${el.localName} can't be rewritten`);
      // Taking these off the page and back would start them over.
      if (el.querySelector('iframe, video, audio, object, embed, canvas')) fail(`text: ${describe(o)} has a frame or player inside; pick a smaller part`);
    }
    for (const el of els) {
      const old = [...el.childNodes];
      el.replaceChildren(o.text);
      const mine = el.firstChild;
      state.undo.push(() => {
        const untouched = mine ? mine.parentNode === el && el.childNodes.length === 1 && mine.data === o.text : !el.childNodes.length;
        if (untouched) el.replaceChildren(...old); // else the page rewrote it since: leave the newer text
        return untouched && el.isConnected;
      });
    }
  };

  // Refused, or matched nothing: not even Morph's own rules stay behind.
  const clearIfUnused = () => {
    if (state.active) return;
    document.adoptedStyleSheets = [...document.adoptedStyleSheets].filter((s) => !state.sheets.includes(s));
    state.sheets.length = 0; state.planted.clear(); state.flood = false;
  };

  // Any change can bring hidden things into view: moving them out, or moving
  // something else that the site's own rules depend on. So look at the whole
  // page before and after, not at what was moved.
  const watching = (change) => {
    const hiddenBefore = unstyled(unseen);
    change();
    if (!hiddenBefore) state.flood = true; // too much to check: all text counts as hidden
    else if (hiddenBefore.length) unstyled(() => { for (const n of hiddenBefore) if (n.isConnected && (n.nodeType === Node.TEXT_NODE ? seen(n) : shown(n))) state.planted.add(n); });
  };

  // ---- A lens the person keeps, applied by the shell as a page starts ----
  // The page has no elements yet. Styling goes on now, so the original is
  // never drawn. Changes follow the page as it's read and as it changes, at
  // most once per frame:
  // - `hide` works like CSS: what matches now is hidden, what no longer does
  //   isn't. (While a list is being read, every row is the last one once.)
  // - `text` and `move` happen once per element, when the page has been read;
  //   until then the element isn't drawn. Later only new content counts, or
  //   moving `li:first-child` away would make the next one first, and so on.
  const keep = (calls) => {
    try {
      guard();
      for (const { css } of calls) {
        if (!css) continue;
        const sheet = new CSSStyleSheet();
        sheet.replaceSync(css);
        checkSheet(sheet.cssRules);
        document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
        state.sheets.push(sheet);
      }
    } catch { clearIfUnused(); return; } // edited into something a lens may not do
    state.active = true;
    state.calls = structuredClone(calls);
    // Morph's own code: if it fails here, the person's other changes still count.
    for (const { theme } of calls) if (theme) try { wear(theme); } catch (e) { console.warn('morph: theme', e); }

    // A page that sets its own adopted sheets drops ours, or puts its own on top.
    const onTop = () => {
      const now = [...document.adoptedStyleSheets], tail = now.slice(-state.sheets.length);
      if (tail.length < state.sheets.length || tail.some((s, i) => s !== state.sheets[i])) document.adoptedStyleSheets = [...now.filter((s) => !state.sheets.includes(s)), ...state.sheets];
    };

    // Each change can touch this many elements in all, so a page that undoes
    // one by making new elements can't keep Morph busy forever.
    const steps = calls.map((c) => (c.changes ?? []).map((o) => ({ o, done: new WeakSet(), want: new Set(), late: new Set(), left: 5000 })));
    const all = steps.flat();
    const contains = all.some((c) => c.o.contains);
    let ready = false, stopped = false, queued = false, blank = new Set(), unblank = false, added = new Set();
    const attempt = (f) => { try { return f(); } catch { return []; } }; // one change that doesn't fit this page mustn't stop the rest

    const toHide = (c, names) => new Set(matches(c.o, { limit: Infinity }).filter((el) => !inControl(flatParent(el)) && !names.some((n) => n.contains(el))));
    // All the hides together, since several can want the same element.
    const settleHides = () => {
      const want = new Set(all.flatMap((c) => [...c.want]));
      for (const el of state.marked) if (!want.has(el) && !state.theirs.has(el)) el.removeAttribute(HIDE);
      for (const el of want) if (!el.hasAttribute(HIDE)) el.setAttribute(HIDE, '');
      state.marked = want;
    };
    const pass = (fresh) => {
      for (const changes of steps) {
        const names = changes.some((c) => c.o.do === 'hide') ? labels() : [];
        // Resolve first, as when it was made: hiding waits for the same reason.
        const work = !ready ? [] : changes.filter((c) => c.o.do !== 'hide' && c.left > 0)
          .map((c) => [c, attempt(() => {
            const outer = c.o.closest ? parsed(c.o.closest) : null;
            const waiting = (el) => c.late.has(outer ? el.closest(outer) : el);
            const els = matches(c.o, { fresh: fresh && ((el) => waiting(el) || fresh(c.o)(el)) }).filter((el) => !c.done.has(el));
            // Nowhere to move them yet: a later pass may find the target.
            c.late = new Set(c.o.do === 'move' && els.length && !find(c.o.target).length ? els : []);
            return c.late.size ? [] : els;
          })]).filter(([, els]) => els.length);
        for (const c of changes) if (c.o.do === 'hide') attempt(() => { c.want = toHide(c, names); });
        settleHides();
        if (work.length) attempt(() => watching(() => {
          for (const [c, els] of work) {
            for (const el of els) c.done.add(el);
            c.left -= els.length;
            const act = (some) => {
              const mark = state.undo.length;
              try { (c.o.do === 'move' ? move : text)(some, c.o); return true; } catch { undoTo(mark); return false; }
            };
            // One that's refused mustn't stop the others. These two put each
            // element first, so go backwards to keep the order.
            if (!act(els) && els.length > 1) for (const el of /^(start|after)$/.test(c.o.to) ? [...els].reverse() : els) act([el]);
          }
        }));
      }
    };
    // A pass costs up to about 10 ms per 5,000 elements, and more when it has
    // to look for revealed text. A page that never stops changing gets one at
    // most a tenth of the time; one that was quiet gets it in the next frame.
    let restUntil = 0;
    const run = () => {
      queued = false;
      if (stopped) return;
      const began = performance.now();
      onTop();
      // New elements and everything around them; `contains` can also start to
      // match an older element when text arrives inside it.
      const inside = added, around = new Set();
      for (const n of inside) for (let p = n.parentNode; p && !around.has(p); p = p.parentNode) around.add(p);
      const isNew = (el) => { for (let p = el; p; p = p.parentNode) if (inside.has(p)) return true; return false; };
      added = new Set();
      pass((o) => (el) => isNew(el) || (!!o.contains && around.has(el)));
      if (!ready) {
        const want = new Set(unblank ? [] : all.filter((c) => c.o.do !== 'hide').flatMap((c) => attempt(() => matches(c.o))));
        for (const el of blank) if (!want.has(el)) el.removeAttribute(WAIT);
        for (const el of want) if (!blank.has(el)) el.setAttribute(WAIT, '');
        blank = want;
      }
      watch.takeRecords(); // our own changes aren't news
      const now = performance.now();
      restUntil = now + Math.min(1000, 9 * (now - began));
    };
    const queue = () => {
      if (queued || stopped) return;
      queued = true;
      // Before the next frame is drawn; the timer is for windows that aren't drawn.
      const go = () => { if (queued) run(); };
      const rest = Math.max(0, restUntil - performance.now());
      if (rest > 8) setTimeout(() => requestAnimationFrame(go), rest); else requestAnimationFrame(go);
      setTimeout(go, rest + 250);
    };
    const watch = new MutationObserver((records) => {
      for (const r of records) { if (r.type === 'characterData') added.add(r.target); else for (const n of r.addedNodes) added.add(n); }
      if (added.size || hides) queue();
    });
    // What a `hide` matches also changes when things go away, or when an
    // attribute its selector asks about does.
    const hides = all.some((c) => c.o.do === 'hide');
    const asked = all.filter((c) => c.o.do === 'hide').flatMap((c) => [...`${c.o.selector} ${c.o.closest ?? ''}`.matchAll(/\[\s*([\w-]+)/g)].map((m) => m[1]));
    const attributes = hides ? { attributeFilter: ['class', 'id', ...asked] } : {};
    const showBlank = () => { for (const el of blank) el.removeAttribute(WAIT); blank = new Set(); };
    const finish = () => {
      if (stopped || ready) return;
      ready = true;
      onTop();
      showBlank();
      pass(null);
      added = new Set();
      watch.takeRecords();
    };
    if (all.length) watch.observe(document, { childList: true, subtree: true, characterData: contains, ...attributes });
    if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', finish, { once: true }); else finish();
    // Sites change, and then a kept lens stops fitting: say how much of it
    // found something, once the page has had time to build itself.
    // Not with an agent's changes on top: those aren't in the file.
    const asSaved = state.fromFile && calls.length === state.saved;
    const count = () => {
      if (stopped || !asSaved) return;
      const styles = (list) => [...list].flatMap((r) => (r instanceof CSSStyleRule ? [r] : styles(r.cssRules ?? [])));
      const css = state.sheets.slice(1, 1 + calls.filter((c) => c.css).length);
      const total = css.reduce((n, s) => n + styles(s.cssRules).length, all.length);
      const idle = css.reduce((n, s) => n + checkSheet(s.cssRules).length, all.filter((c) => !c.want.size && c.left === 5000).length);
      report({ total, matched: Math.max(0, total - idle), lens: state.lens });
    };
    const loaded = () => { onTop(); setTimeout(count, 1000); };
    if (document.readyState === 'complete') loaded(); else addEventListener('load', loaded, { once: true });
    report();
    // A page that takes this long to arrive shows its own words meanwhile.
    setTimeout(() => { if (!ready) { unblank = true; showBlank(); } }, 3000);
    state.kept = {
      stop: () => {
        stopped = true;
        watch.disconnect();
        showBlank();
        for (const c of all) c.want = new Set();
        settleHides();
      },
    };
  };
  if (payload.kept) {
    if (!state.active && !state.saved && document instanceof HTMLDocument && /html/.test(document.contentType)) {
      state.saved = payload.kept.length;
      state.lens = payload.id; // which kept lens a count is about
      state.fromFile = true;
      keep(payload.kept);
    }
    return;
  }
  // The person wants it back after "Show original". Or, with calls given, wants
  // the page to have these and nothing else.
  if (payload.again) {
    const given = Array.isArray(payload.again);
    const calls = given ? payload.again : state.shelved;
    if (given) takeOff(false);
    state.shelved = null;
    if (calls?.length && !state.active) keep(calls);
    return;
  }

  if (payload.theme) {
    if (state.theme?.on) return { already: true };
    try {
      guard();
      wear(payload.theme);
    } catch (e) {
      clearIfUnused();
      return { error: `the theme could not be put on: ${e?.message ?? e}` };
    }
    state.active = true;
    state.shelved = null;
    if (!state.calls.some((c) => c.theme === payload.theme)) state.calls.push({ theme: payload.theme });
    state.fromFile &&= state.calls.length > 1;
    report();
    return { already: false };
  }

  const mark = state.undo.length;
  let sheet, rules = 0, unmatched = [];
  try {
    if (payload.css) {
      sheet = new CSSStyleSheet();
      sheet.replaceSync(payload.css);
      rules = sheet.cssRules.length;
      if (!rules) fail('no valid CSS rules found');
      unmatched = checkSheet(sheet.cssRules);
    }
    // Resolve everything first, so one change can't alter what the next means.
    guard(); // before the lens's own sheet
    const work = payload.changes.map((o) => [o, matches(o)]);
    // How the site's own colours read, without what earlier calls did: a
    // problem stays on the list until it's fixed.
    const readable = unstyled(() => new Map(textNodes().filter(seen).map((n) => [n, contrast(n.parentElement ?? n.getRootNode().host)])));
    let changed = 0;
    const change = () => {
      for (const [o, els] of work) {
        if (!els.length) { unmatched.push(describe(o)); continue; }
        if (o.do === 'hide') hide(els, o); else if (o.do === 'move') move(els, o); else text(els, o);
        changed += els.length;
      }
    };
    if (work.some(([, els]) => els.length)) watching(change); else change();
    if (sheet) { document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet]; state.sheets.push(sheet); }
    state.active ||= !!(rules || changed);
    if (rules || changed) state.calls.push({ css: payload.css ?? null, changes: payload.changes.map(({ refIndex, ...o }) => o) });
    if (state.active) { state.shelved = null; state.fromFile &&= state.calls.length > 1; report(); }
    clearIfUnused();
    // Text that was readable and now isn't. Under 3 is hard for anyone; text
    // that was already faint doesn't count unless it got clearly worse.
    const faint = [];
    settled(() => { for (const [n, was] of readable) {
      const el = n.parentElement ?? n.getRootNode().host;
      if (!n.isConnected || !el.checkVisibility()) continue;
      const is = contrast(el);
      if (is !== null && is < 3 && (was === null || is < was - 0.5)) faint.push({ text: n.data.trim().replace(/\s+/g, ' ').slice(0, 60), contrast: Math.round(is * 10) / 10 });
    } });
    return { rules, changed, themed: !!state.theme?.on, active: state.active, unmatched: unmatched.slice(0, 20), faint: faint.length, faintest: faint.sort((a, b) => a.contrast - b.contrast).slice(0, 8) };
  } catch (e) {
    undoTo(mark); // all or nothing
    if (state.sheets.includes(sheet)) {
      state.sheets.splice(state.sheets.indexOf(sheet), 1);
      document.adoptedStyleSheets = [...document.adoptedStyleSheets].filter((s) => s !== sheet);
    }
    clearIfUnused();
    return { error: String(e?.message ?? e) };
  }
}
