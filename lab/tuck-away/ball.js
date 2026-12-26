// Lab: squeeze a set of tabs into a "ball" that uses no memory, and open it
// again whole. Works on tabs through Chromium's DevTools connection.

/** What a page would lose by being closed. Runs in a world of its own. */
export function look() {
  const meta = (p) => document.querySelector(`meta[property="${p}"],meta[name="${p}"]`)?.content?.slice(0, 300);
  // Never what's secret, and never what the page hid from the person.
  const secret = (e) => ['password', 'hidden', 'file'].includes(e.type) || /^(cc-|one-time-code|current-password|new-password)/.test(e.autocomplete ?? '');
  const fields = [];
  [...document.querySelectorAll('input,textarea,select')].forEach((e, i) => {
    if (secret(e)) return;
    if (e.type === 'checkbox' || e.type === 'radio') { if (e.checked !== e.defaultChecked) fields.push([i, e.checked]); }
    else if (e.tagName === 'SELECT') { if (!e.options[e.selectedIndex]?.defaultSelected) fields.push([i, e.value]); }
    else if (e.value !== e.defaultValue) fields.push([i, e.value]);
  });
  const icon = document.querySelector('link[rel~="icon"]')?.href;
  return {
    url: location.href,
    title: document.title,
    scroll: [scrollX, scrollY],
    fields,
    media: [...document.querySelectorAll('video,audio')].map((m) => Math.floor(m.currentTime)),
    icon: icon ?? new URL('/favicon.ico', location.href).href,
    site: meta('og:site_name') ?? meta('application-name'),
    about: [document.querySelector('h1')?.textContent?.trim().slice(0, 200), meta('description') ?? meta('og:description')].filter(Boolean),
  };
}

/** Put it back once the page has loaded again. */
export function putBack(tab) {
  const all = document.querySelectorAll('input,textarea,select');
  for (const [i, v] of tab.fields) {
    const e = all[i];
    if (!e) continue;
    if (typeof v === 'boolean') e.checked = v; else e.value = v;
    e.dispatchEvent(new Event('input', { bubbles: true }));
    e.dispatchEvent(new Event('change', { bubbles: true }));
  }
  document.querySelectorAll('video,audio').forEach((m, i) => { if (tab.media[i]) m.currentTime = tab.media[i]; });
  scrollTo(...tab.scroll);
}

async function inWorld(cdp, fn, arg) {
  const { frameTree } = await cdp.send('Page.getFrameTree');
  const { executionContextId } = await cdp.send('Page.createIsolatedWorld', { frameId: frameTree.frame.id, worldName: 'morph-tuck' });
  const r = await cdp.send('Runtime.callFunctionOn', { executionContextId, functionDeclaration: String(fn), arguments: arg ? [{ value: arg }] : [], returnByValue: true });
  if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? 'page script failed');
  return r.result.value;
}

/** Close these pages into a ball. Nothing closes until every page is noted. */
export async function tuck(pages, name) {
  const tabs = await Promise.all(pages.map(async (p) => {
    const cdp = await p.context().newCDPSession(p);
    const tab = await inWorld(cdp, look);
    const h = await cdp.send('Page.getNavigationHistory');
    // Chromium can't be handed a history, so this is only to show it.
    tab.before = h.entries.slice(0, h.currentIndex).map((e) => ({ url: e.url, title: e.title })).filter((e) => /^https?:/.test(e.url));
    return tab;
  }));
  const ball = { name, at: new Date().toISOString(), tabs, summary: summarize(tabs) };
  await Promise.all(pages.map((p) => p.close()));
  return ball;
}

/** Open one tab of a ball as it was. */
export async function untuck(context, tab) {
  const p = await context.newPage();
  await p.goto(tab.url, { waitUntil: 'load' });
  await inWorld(await context.newCDPSession(p), putBack, tab);
  return p;
}

// ---- What's in it, in three sizes. All of it is worked out here, without AI. ----

const KNOWN = { 'youtube.com': 'YouTube', 'wikipedia.org': 'Wikipedia', 'github.com': 'GitHub', 'developer.mozilla.org': 'MDN', 'x.com': 'X', 'twitter.com': 'X', 'reddit.com': 'Reddit', 'news.ycombinator.com': 'Hacker News' };
export function siteOf(tab) {
  const host = new URL(tab.url).hostname.replace(/^(www|m|en)\./, '');
  return Object.entries(KNOWN).find(([h]) => host === h || host.endsWith(`.${h}`))?.[1] ?? tab.site ?? host;
}

const DULL = new Set('a an and are as at be but by can do for from has have how i in into is it its more most new no not of on one or our out s so than that the their them then there these they this to top up us use used using was we what when which who why will with you your vs via about all also any been between both each get home page official video free wikipedia encyclopedia youtube github mdn docs web contribute development account other such some may'.split(' '));
const words = (s) => (s.toLowerCase().match(/[\p{L}][\p{L}\p{N}'-]+/gu) ?? []).map((w) => w.replace(/'s$/, ''));

/** Words and pairs of words that several tabs share, most telling first. */
export function topics(tabs, most = 4) {
  const seen = new Map();
  tabs.forEach((t, i) => {
    const mine = new Set();
    // Pairs only within one piece of text, so a title doesn't run into the next.
    for (const text of [t.title, ...t.about]) {
      const w = words(text);
      w.forEach((x, k) => {
        if (DULL.has(x) || x.length < 3) return;
        mine.add(x);
        const y = w[k + 1];
        if (y && !DULL.has(y) && y.length > 2) mine.add(`${x} ${y}`);
      });
    }
    for (const x of mine) seen.set(x, (seen.get(x) ?? new Set()).add(i));
  });
  const score = ([x, on]) => on.size * (x.includes(' ') ? 1.8 : 1);
  const chosen = [];
  const covered = new Set();
  for (const [x, on] of [...seen].filter(([, on]) => on.size > 1).sort((a, b) => score(b) - score(a))) {
    // Each topic has to add tabs that no topic before it covers.
    if (![...on].some((i) => !covered.has(i))) continue;
    if (chosen.some((c) => c.topic.split(' ').some((p) => x.split(' ').includes(p)))) continue;
    chosen.push({ topic: x, tabs: on.size });
    on.forEach((i) => covered.add(i));
    if (chosen.length === most) break;
  }
  return { topics: chosen, other: tabs.length - covered.size };
}

export function summarize(tabs) {
  const kinds = {};
  for (const t of tabs) kinds[siteOf(t)] = (kinds[siteOf(t)] ?? 0) + 1;
  const { topics: found, other } = topics(tabs);
  return {
    count: `${tabs.length} page${tabs.length === 1 ? '' : 's'}`,
    kinds: Object.entries(kinds).sort((a, b) => b[1] - a[1]).map(([k, n]) => `${n} ${k}`).join(', '),
    topics: found.map((t) => `${t.topic} (${t.tabs})`).join(', ') + (other && found.length ? `, and ${other} other${other === 1 ? '' : 's'}` : ''),
  };
}
