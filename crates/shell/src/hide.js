// Hides what the ad lists say to hide (hide.rs). Runs in a world of its own
// in each page. `css`: rules for this site; `general`: whether the lists'
// general rules apply too, which are looked up by the page's own class names
// and ids as they appear, since there are too many to give every page.
(css, general) => {
  const sheet = new CSSStyleSheet();
  const names = { classes: new Set(), ids: new Set() };
  let fresh = { classes: [], ids: [] };
  let wake = null;
  let timer = 0;
  // A page that sets its own list drops ours.
  const put = () => {
    if (!document.adoptedStyleSheets.includes(sheet)) document.adoptedStyleSheets.push(sheet);
  };
  const tell = () => {
    timer = 0;
    if (!wake || !(fresh.classes.length || fresh.ids.length)) return;
    const [done, news] = [wake, fresh];
    [wake, fresh] = [null, { classes: [], ids: [] }];
    done(news);
  };
  const note = (kind, name) => {
    if (!name || names[kind].has(name)) return;
    names[kind].add(name);
    fresh[kind].push(name);
  };
  const read = (el) => {
    note('ids', el.id && String(el.id));
    for (const c of el.classList) note('classes', c);
  };
  const scan = (el) => {
    read(el);
    if (el.firstElementChild) el.querySelectorAll('[class],[id]').forEach(read);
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
  };
  new MutationObserver((changes) => {
    put();
    if (!general) return;
    for (const { addedNodes } of changes) for (const n of addedNodes) if (n.nodeType === 1) scan(n);
    // At once for the first names, then in groups.
    timer ||= setTimeout(tell, names.classes.size > 200 ? 100 : 0);
  }).observe(document, { childList: true, subtree: true });
  if (general && document.documentElement) scan(document.documentElement);
  const first = globalThis.__morphHide.add(css);
  return general ? first : null;
}
