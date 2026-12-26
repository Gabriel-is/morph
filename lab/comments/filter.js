// Runs in the page, in a world of its own. Nothing is deleted and nothing is
// sent to the site: it only changes what you see.

/** Where comments are. A real version would find them on any site. */
export const SITES = {
  'news.ycombinator.com': { text: '.comtr .commtext' },
  'www.youtube.com': { text: 'ytd-comment-view-model #content-text' },
  'dou.ua': { text: '.b-comment .comment_text, .b-comment .b-typo' },
  'comments.test': { text: '.comment p' },
};

/** The comments that haven't been read yet. */
export const read = (selector) => {
  // A symbol: an element with the id "comments" would answer to a plain name.
  const { all, known } = globalThis[Symbol.for('morph')] ??= { all: new Map(), known: new WeakSet(), peeking: false };
  const out = [];
  for (const e of document.querySelectorAll(selector)) {
    if (known.has(e) || e.querySelector(selector)) continue;
    const text = e.innerText.trim();
    if (!text) continue;
    known.add(e);
    const id = String(all.size);
    all.set(id, { e, text });
    out.push({ id, text });
  }
  return out;
};

export const apply = (answers) => {
  const mine = globalThis[Symbol.for('morph')], { all } = mine;
  const hide = (e, yes) => (yes ? e.style.setProperty('display', 'none', 'important') : e.style.removeProperty('display'));
  const el = (tag, css, text) => { const n = document.createElement(tag); n.style.cssText = `all:revert;font:inherit;color:inherit;${css}`; n.textContent = text ?? ''; return n; };
  const WHY = { mean: 'looks unkind', spam: 'looks like spam' };
  for (const a of answers) {
    const c = all.get(a.id);
    if (!c) continue;
    c.kind = a.kind;
    if (a.english && a.english.trim() !== c.text) {
      const t = el('div', 'font-style:italic;white-space:pre-wrap;cursor:help', a.english);
      t.lang = 'en';
      t.title = c.text;
      const undo = el('button', 'font:12px system-ui;font-style:normal;margin-left:6px;cursor:pointer', 'Original');
      // Only this comment: the others stay translated.
      undo.onclick = (ev) => { if (ev.isTrusted) { t.remove(); c.t = null; hide(c.e, false); } };
      t.append(undo);
      c.e.before(t);
      c.t = t;
      hide(c.e, true);
    }
    if (!WHY[a.kind]) continue;
    // The place stays, and so do the replies under it.
    const show = el('button', 'display:block;font:13px system-ui;opacity:.75;cursor:pointer;padding:2px 8px;margin:4px 0', `Hidden: ${WHY[a.kind]}. Show`);
    show.onclick = (ev) => { if (ev.isTrusted) { c.shown = true; draw(); } };
    (c.t ?? c.e).before(show);
    c.show = show;
  }
  function draw() {
    const n = { mean: 0, spam: 0 };
    for (const c of all.values()) {
      if (!c.show) continue;
      n[c.kind]++;
      const open = c.shown || mine.peeking;
      hide(c.show, open);
      hide(c.t ?? c.e, !open);
      // What you peeked at still looks different from the rest.
      (c.t ?? c.e).style.opacity = open && !c.shown ? '.55' : '';
    }
    let bar = mine.bar;
    if (!bar) {
      const host = document.createElement('div');
      host.style.cssText = 'all:initial!important;position:fixed!important;right:16px!important;bottom:16px!important;z-index:2147483647!important';
      bar = mine.bar = host.attachShadow({ mode: 'closed' });
      // Piece by piece: YouTube refuses HTML made from text.
      const style = new CSSStyleSheet();
      style.replaceSync('div{font:14px system-ui;background:#222;color:#fff;border-radius:10px;padding:10px 14px;display:flex;gap:12px;align-items:center;box-shadow:0 2px 12px #0006}button{font:inherit;font-weight:600;border:0;border-radius:6px;padding:4px 10px;cursor:pointer}');
      bar.adoptedStyleSheets = [style];
      const box = document.createElement('div');
      box.append(document.createElement('span'), document.createElement('button'));
      bar.append(box);
      bar.querySelector('button').onclick = (ev) => { if (ev.isTrusted) { mine.peeking = !mine.peeking; draw(); } };
      document.documentElement.append(host);
    }
    const total = n.mean + n.spam;
    bar.querySelector('span').textContent = total ? `${total} of ${all.size} hidden: ${n.mean} unkind, ${n.spam} spam` : `Nothing hidden in ${all.size} comments`;
    const b = bar.querySelector('button');
    b.textContent = mine.peeking ? 'Hide again' : 'Peek';
    b.hidden = !total;
  }
  draw();
  return mine.bar.querySelector('span').textContent;
};
