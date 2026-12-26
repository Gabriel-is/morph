// Runs in the page, in a world of its own: everything there that could be a way
// to cancel, reach someone, find a job or complain. It only reads.
export const collect = () => {
  const tidy = (t) => (typeof t === 'string' ? t : '').replace(/\s+/g, ' ').trim();
  const out = [], els = [], roots = [document];
  const seen = (e) => e.checkVisibility({ visibilityProperty: true, opacityProperty: true });
  // Many sites keep their footer or help menu in shadow roots.
  for (const r of roots) for (const e of r.querySelectorAll('*')) if (e.shadowRoot) roots.push(e.shadowRoot);
  const url = (h) => { try { return new URL(h, document.baseURI).href; } catch { return ''; } };
  const part = (e) => {
    for (let n = e; n; n = n.parentElement ?? n.getRootNode().host) {
      if (n.matches?.('footer, [role=contentinfo]')) return 'footer';
      if (n.matches?.('header, nav, [role=navigation], [role=banner]')) return 'menu';
      if (n.matches?.('main, article, [role=main]')) return 'main';
    }
    return '';
  };
  const add = (e, what) => { els.push(e); out.push({ id: out.length, part: part(e), visible: seen(e), ...what }); };
  for (const r of roots) for (const e of r.querySelectorAll('a[href], button, [role=button], [role=link], input[type=submit], summary')) {
    const text = tidy(e.innerText) || tidy(e.getAttribute('aria-label')) || tidy(e.value) || tidy(e.querySelector('img')?.alt) || tidy(e.textContent);
    const href = e.matches('a') ? url(e.getAttribute('href')) : '';
    if (!text && !/^(tel|mailto):/.test(href)) continue;
    // The sentence around a link often says what it's for, when the link says "here".
    const block = e.closest('p, li, td, dd');
    const near = block ? tidy(block.innerText).slice(0, 240) : '';
    add(e, { text: text.slice(0, 120), href, near: near === text ? '' : near });
  }
  // Numbers and addresses that are only written out.
  for (const r of roots) {
    const w = document.createTreeWalker(r === document ? document.body : r, NodeFilter.SHOW_TEXT);
    for (let n; (n = w.nextNode());) {
      const e = n.parentElement;
      if (!e || e.closest('script, style, noscript, template, a, button')) continue;
      for (const m of n.data.matchAll(/(?<![\w\d-])(\+?1[-. ]?)?(\(\d{3}\) ?|\d{3}[-. ])(\d{3}[-. ]\d{4}|[A-Z]{7}|[A-Z\d]{3}-[A-Z\d]{4})\b|[\w.+-]+@[\w-]+\.[\w.-]*\w/g)) add(e, { text: m[0], href: '', near: tidy(e.innerText).slice(0, 240), written: true });
    }
  }
  globalThis[Symbol.for('morph')] = els;
  return { title: document.title, url: location.href, site: document.querySelector('meta[property="og:site_name"]')?.content ?? '', all: out };
};

/** A world of Morph's own in the page: the page's scripts can't change what runs there. */
export async function worldOf(page) {
  const cdp = await page.context().newCDPSession(page);
  const { frameTree } = await cdp.send('Page.getFrameTree');
  const { executionContextId } = await cdp.send('Page.createIsolatedWorld', { frameId: frameTree.frame.id, worldName: 'finder' });
  return async (fn, ...args) => {
    const r = await cdp.send('Runtime.evaluate', { contextId: executionContextId, expression: `(${fn})(...${JSON.stringify(args)})`, returnByValue: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
    return r.result.value;
  };
}
