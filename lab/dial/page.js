// Runs in the page, in a world of its own.

/** The page's running text, one entry a paragraph. Only reads. */
export const paragraphs = () => {
  const keep = [], out = [];
  for (const e of document.querySelectorAll('p, li, blockquote, dd')) {
    if (!e.checkVisibility() || e.querySelector('p, li, blockquote') || e.closest('nav, header, footer, aside, form, pre, code, table, [contenteditable], [role=navigation]')) continue;
    const parts = [];
    let text = '';
    const w = document.createTreeWalker(e, NodeFilter.SHOW_TEXT);
    for (let n; (n = w.nextNode());) {
      if (n.parentElement.closest('script, style, sup, code, button, textarea, select')) { text += ' '; continue; }
      parts.push({ node: n, at: text.length }); text += n.data;
    }
    if (text.trim().split(/\s+/).length < 8) continue;
    out.push({ id: keep.length, text: text.replace(/[\n\t\u00a0]/g, ' ') }); keep.push(parts);
  }
  globalThis[Symbol.for('morph dial')] = { keep, lines: [] };
  return out;
};

/** Shows exactly these words, in place of whatever was shown before. */
export const swap = (words) => {
  const me = globalThis[Symbol.for('morph dial')];
  // The page's own text goes back first, the very same nodes.
  for (const [line, node] of me.lines) line.replaceWith(node);
  me.lines = []; me.about = new Map(); me.close?.();
  if (!me.sheet) {
    me.sheet = new CSSStyleSheet();
    me.sheet.replaceSync(`morph-word { background: #ffd70055; border-bottom: 2px solid #e0a800; border-radius: 3px; cursor: help; } morph-word[new] { background: #4aa3ff40; border-color: #2f7fd6; }`);
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, me.sheet];
    document.addEventListener('pointerover', (e) => { const w = e.target.closest?.('morph-word'); if (w && me.about.has(w)) me.open(w, me.about.get(w)); });
    document.addEventListener('pointerout', (e) => { if (e.target.closest?.('morph-word')) me.close(); });
  }
  const by = Map.groupBy(words, (w) => w.id);
  let done = 0;
  for (const [id, list] of by) for (const { node, at } of me.keep[id]) {
    // Only inside one piece of text, so no link or bold word is ever cut in half.
    const here = list.filter((w) => w.at >= at && w.end <= at + node.length).sort((a, b) => a.at - b.at);
    if (!here.length || !node.isConnected) continue;
    const line = document.createElement('morph-line');
    let from = 0;
    for (const w of here) {
      const e = document.createElement('morph-word');
      e.lang = 'uk'; e.textContent = w.uk; if (w.level > 2) e.setAttribute('new', '');
      line.append(node.data.slice(from, w.at - at), e); from = w.end - at;
      me.about.set(e, { ...w, en: node.data.slice(w.at - at, w.end - at) }); done++;
    }
    line.append(node.data.slice(from)); node.replaceWith(line); me.lines.push([line, node]);
  }
  me.open = (e, w) => {
    me.close();
    const host = document.createElement('morph-card');
    host.style.cssText = 'all: initial; position: fixed; inset: 0; z-index: 2147483647; pointer-events: none;';
    const root = host.attachShadow({ mode: 'closed' }), css = new CSSStyleSheet();
    css.replaceSync(`div { position: fixed; max-width: 320px; padding: 12px 14px; border-radius: 12px; background: #fff; color: #1d1d1f; font: 14px/1.45 system-ui; box-shadow: 0 6px 30px #0004; } b { font-size: 16px; } p { margin: 6px 0 0; } i { color: #6e6e73; font-style: normal; font-size: 12.5px; }
      @media (prefers-color-scheme: dark) { div { background: #2a2a2d; color: #f5f5f7; } i { color: #a1a1a6; } }`);
    root.adoptedStyleSheets = [css];
    const make = (tag, text) => { const x = document.createElement(tag); x.textContent = text; return x; };
    const box = make('div', ''); box.append(make('b', w.uk), make('p', `Here: “${w.en.replace(/\s+/g, ' ')}”`));
    for (const x of w.words) {
      const p = make('p', `${x.stressed}${x.gloss ? `: ${x.gloss}` : ''}`);
      const more = [x.why && (x.form.toLowerCase() === x.word ? '' : `${x.form} is ${x.why}`), x.level > 2 ? 'new word' : ''].filter(Boolean).join(' · ');
      if (more) p.append(document.createElement('br'), make('i', more));
      box.append(p);
    }
    root.append(box); document.documentElement.append(host);
    const r = e.getBoundingClientRect(), b = box.getBoundingClientRect();
    box.style.left = `${Math.max(8, Math.min(r.left, innerWidth - b.width - 8))}px`;
    box.style.top = `${r.bottom + b.height + 8 < innerHeight ? r.bottom + 6 : r.top - b.height - 6}px`;
    me.card = host; me.said = box.innerText;
  };
  me.close = () => { me.card?.remove(); me.card = null; };
  return done;
};
