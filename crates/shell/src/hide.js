// Hides what the ad lists say to hide (hide.rs). Runs in a world of its own
// in each page, though the page can see the rules it adds. `css`: rules for this site; `general`: whether the lists'
// general rules apply too, which are looked up by the page's own class names
// and ids as they appear, since there are too many to give every page.
(css, general) => {
  globalThis.__morphHide?.stop(); // a page brought back whole by Back
  const sheet = new CSSStyleSheet();
  const names = { classes: new Set(), ids: new Set() };
  let fresh = { classes: [], ids: [] };
  let wake = null;
  let timer = 0;
  // A page that sets its own list drops ours.
  const put = () => {
    sheet.disabled = false;
    if (sheet.cssRules.length && !document.adoptedStyleSheets.includes(sheet)) document.adoptedStyleSheets.push(sheet);
  };
  const tell = () => {
    timer = 0;
    if (!wake || !(fresh.classes.length || fresh.ids.length)) return;
    const [done, news] = [wake, fresh];
    [wake, fresh] = [null, { classes: [], ids: [] }];
    done(news);
  };
  const note = (kind, name) => {
    // The limits are for a page that makes up names without end.
    if (!name || name.length > 200 || names[kind].size >= 20000 || names[kind].has(name)) return;
    names[kind].add(name);
    fresh[kind].push(name);
  };
  // Not `el.id`: a form answers that with its field of that name.
  const { getAttribute, querySelectorAll } = Element.prototype;
  const read = (el) => {
    note('ids', getAttribute.call(el, 'id'));
    for (const c of (getAttribute.call(el, 'class') || '').split(/\s+/)) note('classes', c);
  };
  const scan = (el) => {
    read(el);
    querySelectorAll.call(el, '[class],[id]').forEach(read);
  };
  const next = () => new Promise((done) => {
    wake = done;
    timer ||= setTimeout(tell, 0);
  });
  globalThis.__morphHide = {
    add(more) {
      for (const rule of more) {
        try { sheet.insertRule(rule, sheet.cssRules.length); } catch { /* a selector Chromium doesn't know */ }
      }
      put();
      return next();
    },
    stop() {
      watcher.disconnect();
      document.adoptedStyleSheets = document.adoptedStyleSheets.filter((s) => s !== sheet);
    },
  };
  const watcher = new MutationObserver((changes) => {
    put();
    if (!general) return;
    for (const { type, target, addedNodes } of changes) {
      if (type === 'attributes') read(target);
      else for (const n of addedNodes) if (n instanceof Element) scan(n);
    }
    // At once for the first names, then in groups.
    timer ||= setTimeout(tell, names.classes.size > 200 ? 100 : 0);
  });
  watcher.observe(document, { childList: true, subtree: true, attributeFilter: ['class', 'id'] });
  if (general && document.documentElement) scan(document.documentElement);
  const first = globalThis.__morphHide.add(css);
  return general ? first : null;
}
