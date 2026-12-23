// Applies and undoes lenses. Runs in Morph's isolated world, so the page can't
// call or patch it; a lens itself is only data (docs/design/lenses.md).
// `refs` are the elements for changes that named a snapshot ref.
(payload, ...refs) => {
  const state = (globalThis.__morphLens ??= { sheets: [], undo: [], active: false });
  const MAX = 1000;
  // Things a person acts on. A lens must not change what one says it does.
  const CONTROL = 'a, area, button, input, select, textarea, option, optgroup, label, legend, summary, output, meter, progress, [contenteditable]:not([contenteditable="false"]), '
    + ['button', 'link', 'menuitem', 'menuitemcheckbox', 'menuitemradio', 'tab', 'checkbox', 'switch', 'radio', 'option', 'textbox', 'searchbox', 'combobox', 'slider', 'spinbutton'].map((r) => `[role="${r}" i]`).join(', ');

  const undoTo = (mark) => {
    let lost = 0;
    while (state.undo.length > mark) if (state.undo.pop()() === false) lost++;
    return lost;
  };

  if (payload.remove) {
    const had = state.active;
    state.active = false;
    document.adoptedStyleSheets = [...document.adoptedStyleSheets].filter((s) => !state.sheets.includes(s));
    state.sheets.length = 0;
    return { had, lost: undoTo(0) };
  }

  const fail = (m) => { throw new Error(`lens: ${m}`); };
  const describe = (o) => `${o.do} ${o.ref ?? o.selector}${o.contains ? ` containing ${JSON.stringify(o.contains)}` : ''}`;
  const find = (selector) => {
    try { return [...document.querySelectorAll(selector)]; } catch { return fail(`not a valid selector: ${selector}`); }
  };
  const movable = (el) => el !== document.documentElement && el !== document.body && el !== document.head && !document.head?.contains(el);
  const matches = (o) => {
    let els = o.ref ? [refs[o.refIndex]] : find(o.selector);
    if (o.contains) { const c = o.contains.toLowerCase(); els = els.filter((e) => e.textContent.toLowerCase().includes(c)); }
    if (o.closest) { try { els = els.map((e) => e.closest(o.closest)).filter(Boolean); } catch { fail(`not a valid selector: ${o.closest}`); } }
    els = [...new Set(els)].filter((e) => e.isConnected && movable(e));
    if (els.length > MAX) fail(`${describe(o)} matches ${els.length} elements; the limit is ${MAX}`);
    return els;
  };

  // CSS could make a button say something else, with generated text, list
  // markers or fonts. So this lists what's allowed, not what's forbidden:
  // these kinds of rules, plain keywords for the properties that can draw
  // text, and strings nowhere else but in font names and the like.
  const known = (...names) => names.map((n) => globalThis[n]).filter(Boolean);
  const GROUPS = known('CSSMediaRule', 'CSSSupportsRule', 'CSSContainerRule', 'CSSLayerBlockRule', 'CSSScopeRule', 'CSSStartingStyleRule', 'CSSKeyframesRule');
  const DECLARATIONS = known('CSSStyleRule', 'CSSKeyframeRule', 'CSSNestedDeclarations');
  const HARMLESS = known('CSSLayerStatementRule');
  const DRAWS_TEXT = /^(all|content|quotes|list-style-type|text-overflow|hyphenate-character|-webkit-hyphenate-character|text-emphasis-style|-webkit-text-emphasis-style|block-ellipsis|line-clamp)$/;
  const TAKES_STRINGS = /^(font-family|font-feature-settings|font-variation-settings|font-language-override|grid-template-areas|grid-template)$/;
  const checkStyle = (style) => {
    for (const p of style) {
      const v = style.getPropertyValue(p).trim();
      if (DRAWS_TEXT.test(p)) {
        // An empty value means var() in a shorthand: it could become anything.
        const ok = /^[a-z][a-z0-9 -]*$/i.test(v) || (p === 'content' && /^(["'])[^"'\\]?\1$/u.test(v));
        if (!ok) fail(`CSS may not add text: ${p} takes only plain keywords${p === 'content' ? ' or a single character' : ''}, not ${v || 'var()'}`);
      } else if (/["']|\battr\(/i.test(v) && !(TAKES_STRINGS.test(p) && !/\battr\(/i.test(v))) {
        fail(`CSS may not add text: ${p} can't hold a string or attr()`);
      }
    }
  };
  // Returns the selectors that match nothing on the page right now.
  const checkSheet = (rules) => {
    const unmatched = [];
    for (const r of rules) {
      const is = (kinds) => kinds.some((k) => r instanceof k);
      if (!is(GROUPS) && !is(DECLARATIONS) && !is(HARMLESS)) fail(`CSS may not use ${/^@[\w-]+/.exec(r.cssText)?.[0] ?? 'this kind of rule'}`);
      if (is(DECLARATIONS)) checkStyle(r.style);
      if (r.cssRules?.length) unmatched.push(...checkSheet(r.cssRules));
      if (r instanceof CSSStyleRule && !(r.parentRule instanceof CSSStyleRule)) {
        // Pseudo-elements and states (":hover") match nothing when asked about.
        const plain = r.selectorText.replace(/::[\w-]+(\([^)]*\))?/g, '').replace(/:(hover|focus(-within|-visible)?|active|visited|link|before|after|first-line|first-letter)\b/g, '');
        try { if (plain.trim() && !document.querySelector(plain)) unmatched.push(r.selectorText); } catch { /* can't tell */ }
      }
    }
    return unmatched;
  };
  const inControl = (el) => el?.closest?.(CONTROL);
  // Elements whose text names a control from elsewhere on the page.
  const labels = () => [...document.querySelectorAll('[aria-labelledby], [aria-describedby]')].filter((c) => c.matches(CONTROL))
    .flatMap((c) => `${c.getAttribute('aria-labelledby') ?? ''} ${c.getAttribute('aria-describedby') ?? ''}`.split(/\s+/)).filter(Boolean)
    .map((id) => document.getElementById(id)).filter(Boolean);

  // A marker and one rule, not inline style: under a strict CSP, touching
  // el.style wipes what the attribute held. The :not() only adds weight, so
  // the rule beats the site's own !important ones.
  const HIDE = 'data-morph-hide';
  const hide = (els, o) => {
    if (els.some((el) => inControl(el.parentElement))) fail(`${describe(o)} would change what a link, button or form field says; hide the whole control instead`);
    if (!state.hider) {
      state.hider = new CSSStyleSheet();
      state.hider.replaceSync(`[${HIDE}]:not(#m#m#m#m) { display: none !important }`);
    }
    if (!document.adoptedStyleSheets.includes(state.hider)) {
      document.adoptedStyleSheets = [...document.adoptedStyleSheets, state.hider];
      state.sheets.push(state.hider);
    }
    for (const el of els) {
      if (el.hasAttribute(HIDE)) continue;
      el.setAttribute(HIDE, '');
      state.undo.push(() => { el.removeAttribute(HIDE); return el.isConnected; });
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
    if (inControl(parent) || all.some((el) => inControl(el.parentElement))) fail('move: nothing can be moved into or out of a link, button or form field');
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
      if (el.closest(CONTROL) || el.querySelector(CONTROL)) fail(`text: ${describe(o)} would change what a link, button or form field says`);
      if (el.matches('script, style, noscript, template, iframe, svg, svg *')) fail(`text: ${el.localName} can't be rewritten`);
    }
    for (const el of els) {
      const old = [...el.childNodes];
      el.replaceChildren(o.text);
      const mine = el.firstChild;
      state.undo.push(() => {
        const untouched = mine ? mine.parentNode === el && el.childNodes.length === 1 : !el.childNodes.length;
        if (untouched) el.replaceChildren(...old); // else the page rewrote it since: leave the newer text
        return untouched && el.isConnected;
      });
    }
  };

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
    const work = payload.changes.map((o) => [o, matches(o)]);
    let changed = 0;
    for (const [o, els] of work) {
      if (!els.length) { unmatched.push(describe(o)); continue; }
      if (o.do === 'hide') hide(els, o); else if (o.do === 'move') move(els, o); else text(els, o);
      changed += els.length;
    }
    if (sheet) { document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet]; state.sheets.push(sheet); }
    state.active ||= !!(rules || changed);
    return { rules, changed, active: state.active, unmatched: unmatched.slice(0, 20) };
  } catch (e) {
    undoTo(mark); // all or nothing
    return { error: String(e?.message ?? e) };
  }
}
