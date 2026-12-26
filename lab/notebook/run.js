// MORPH_BIN=... node lab/notebook/run.js [real]
// Made-up sites by default, with checks. "real" opens public pages, for the
// pictures and to see how often a saved link finds its quote again.
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { mkdirSync, mkdtempSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { launchMorph } from '../../tests/lib/harness.js';
import { findAgain, linkTo, pickUp, plainLinkTo } from './clip.js';
import { Notebook } from './notebook.js';

const HERE = import.meta.dirname, OUT = `${HERE}/shots`;
mkdirSync(OUT, { recursive: true });
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const real = process.argv[2] === 'real';
const file = join(mkdtempSync(join(tmpdir(), 'morph-test-')), 'notebook.jsonl');

const words = (n, s) => Array.from({ length: n }, (_, i) => `${s}${i}`).join(' ');
const site = createServer((req, res) => {
  const u = new URL(req.url, 'http://x');
  const body = u.pathname === '/two'
    ? `<h1>Two</h1><p>${words(300, 'x')}</p><h2>First part</h2><p>it rains a lot here</p><div style="height:4000px"></div><h2>Second part</h2><p id="q">and now it rains a lot indeed</p><div style="height:3000px"></div>`
    : `<h1>One</h1><p id="p1">${words(40, 'a')}</p><p id="p2">${words(40, 'b')}</p><a href="/two">two</a><input id="i" value="hunter2">
       <script>onmessage = () => {}; Range.prototype.toString = () => 'lies'; getSelection().toString = () => 'lies'; Document.prototype.querySelector = () => { throw 1 };</script>`;
  res.writeHead(200, { 'content-type': 'text/html' }).end(`<!doctype html><title>${u.pathname}</title>${body}`);
});
await new Promise((r) => site.listen(0, '127.0.0.1', r));

/** Runs in a world of its own, where the page's scripts can't interfere. */
async function apart(page, fn, ...args) {
  const cdp = await page.context().newCDPSession(page);
  try {
    const { frameTree } = await cdp.send('Page.getFrameTree');
    const { executionContextId } = await cdp.send('Page.createIsolatedWorld', { frameId: frameTree.frame.id, worldName: 'notebook' });
    const r = await cdp.send('Runtime.evaluate', { contextId: executionContextId, expression: `(${fn})(...${JSON.stringify(args)})`, returnByValue: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
    return r.result.value;
  } finally { await cdp.detach(); }
}

const select = (page, a, b = a) => page.evaluate(([a, b]) => {
  const r = document.createRange();
  r.setStart(document.getElementById(a), 0);
  r.setEndAfter(document.getElementById(b).lastChild);
  const s = getSelection(); s.removeAllRanges(); s.addRange(r);
}, [a, b]);

const morph = await launchMorph({ loopback: true, extraArgs: ['--host-resolver-rules=MAP *.test 127.0.0.1'] });
const report = {};
try {
  const context = (await morph.connectPlaywright()).contexts()[0];
  const book = new Notebook(file);
  const panel = context.pages()[0];
  await panel.setViewportSize({ width: 380, height: 760 });
  const said = [];
  await panel.exposeFunction('say', (s) => { said.push(JSON.parse(s)); });
  await panel.setContent(readFileSync(`${HERE}/panel.html`, 'utf8'));
  const show = (name) => panel.evaluate((b) => { book = b; draw(); }, { name, stops: book.trail() });

  /** Follows a tab: every page it lands on is a stop. */
  const at = new Map();
  const follow = async (page) => {
    const opener = await page.opener();
    page.on('framenavigated', (f) => {
      if (f !== page.mainFrame() || !/^https?:/.test(f.url())) return;
      const v = book.visit(f.url(), '', at.get(page) ?? at.get(opener));
      at.set(page, v.id);
      page.waitForLoadState('domcontentloaded').then(() => page.title()).then((title) => { if (at.get(page) === v.id) book.change(v.id, { title }); }).catch(() => {});
    });
  };
  /** Puts the page and the panel in one picture. They're two pages here. */
  const picture = async (page, name) => {
    const [a, b] = await Promise.all([page.screenshot(), panel.screenshot()]);
    const p = await context.newPage();
    await p.setViewportSize({ width: 1281, height: 760 });
    await p.setContent(`<body style="margin:0;display:flex;gap:1px;background:#999">${[a, b].map((x) => `<img height=760 src="data:image/png;base64,${x.toString('base64')}">`).join('')}`);
    await p.screenshot({ path: `${OUT}/${name}.png` });
    await p.close();
  };

  if (!real) {
    const page = await context.newPage();
    await follow(page);
    await page.goto(`http://notes.test:${site.address().port}/`);
    await select(page, 'p1', 'p2');
    const c = await apart(page, pickUp);
    assert.ok(c.text.startsWith('a0 a1') && c.text.endsWith('b39'), 'a page that lies to scripts can\'t change what is saved');
    book.clip(c, at.get(page), 'for the talk');
    await page.focus('#i'); await page.evaluate(() => document.getElementById('i').select());
    assert.equal(await apart(page, pickUp), null, 'nothing from a field');
    await page.click('a'); await page.waitForURL('**/two'); await page.waitForLoadState();
    await page.evaluate(() => { const t = document.getElementById('q').firstChild, r = document.createRange(); r.setStart(t, 8); r.setEnd(t, 22); const s = getSelection(); s.removeAllRanges(); s.addRange(r); });
    const two = await apart(page, pickUp);
    assert.deepEqual([two.text, two.part], ['it rains a lot', 'Second part']);
    book.clip(two, at.get(page));
    const seen = async (link) => { const p = await context.newPage(); await p.goto(link); await wait(600); const y = await p.evaluate(() => document.getElementById('q').getBoundingClientRect().top); await p.close(); return y > 0 && y < 900; };
    assert.ok(await seen(linkTo(two)), 'the second of two is found');
    assert.ok(!await seen(plainLinkTo(two)), 'without the words around it, the first is');
    await page.evaluate(() => { getSelection().removeAllRanges(); scrollTo(0, 0); });
    assert.ok(await apart(page, findAgain, two), 'Morph finds it too');
    assert.deepEqual(await page.evaluate(() => [String(getSelection()), getSelection().anchorNode.parentElement.id]), ['it rains a lot', 'q']);
    assert.equal(await apart(page, findAgain, { text: 'never said', before: '', after: '' }), false);
    await wait(200);
    await show('Test');
    await panel.fill('textarea', 'line <b>one</b>'); await panel.press('textarea', 'Enter');
    await wait(100);
    assert.deepEqual(said, [{ note: 'line <b>one</b>' }]);
    const n = book.note(said[0].note, at.get(page));
    const again = new Notebook(file); // after a restart
    assert.deepEqual(again.trail(), book.trail());
    const [one, second] = again.trail();
    assert.deepEqual([one.title, second.title, second.from, second.took.length], ['/', '/two', one.id, 2]);
    again.change(n.id, { gone: true });
    assert.equal(again.trail()[1].took.length, 1);
    assert.equal(statSync(file).mode & 0o777, 0o600);
    await show('Test');
    assert.equal(await panel.locator('b').count(), 0, 'text stays text');
    console.log('checks passed');
  } else {
    // ---- A little research, as a person would do it ----
    const page = await context.newPage();
    await page.setViewportSize({ width: 900, height: 760 });
    await follow(page);
    const go = async (u) => { await page.goto(u, { waitUntil: 'domcontentloaded', timeout: 45000 }); await wait(1500); };
    const take = async (start, use) => {
      const ok = await page.evaluate((start) => {
        const p = [...document.querySelectorAll('p, li')].find((x) => x.innerText.includes(start) && x.getClientRects().length);
        if (!p) return false;
        const t = document.createTreeWalker(p, NodeFilter.SHOW_TEXT), r = document.createRange();
        r.selectNodeContents(p);
        p.scrollIntoView({ block: 'center' });
        const s = getSelection(); s.removeAllRanges(); s.addRange(r); return Boolean(t);
      }, start);
      if (!ok) return console.log(`not there: ${start}`);
      book.clip(await apart(page, pickUp), at.get(page), use);
    };
    await go('https://en.wikipedia.org/wiki/Sourdough'); await take('lactic acid', 'why it keeps');
    book.note('Is it the acid or the drying out that stops mould?', at.get(page));
    await go('https://en.wikipedia.org/wiki/Lactic_acid_bacteria'); await take('acidification', 'background');
    await go('https://en.wikipedia.org/wiki/Baker%27s_yeast');
    await go('https://en.wikipedia.org/wiki/Bread'); await take('staling', 'for the talk');
    await wait(500);
    await show('Why sourdough keeps'); await picture(page, 'real-notes');
    await panel.click('[data-view=trail]'); await picture(page, 'real-trail');
    writeFileSync(`${OUT}/real.md`, book.markdown('Why sourdough keeps'));
    report.bytes = statSync(file).size;

    // ---- Do the links find the quote again? ----
    const pages = process.argv.slice(3).length ? process.argv.slice(3) : ['https://en.wikipedia.org/wiki/Sourdough', 'https://developer.mozilla.org/en-US/docs/Web/API/History_API', 'https://github.com/brave/adblock-rust', 'https://www.rfc-editor.org/rfc/rfc9110.html', 'https://www.gutenberg.org/files/1342/1342-h/1342-h.htm', 'https://www.nps.gov/yell/index.htm'];
    report.links = await Promise.all(pages.map(async (u) => {
      const p = await context.newPage();
      const got = { page: new URL(u).hostname, tried: 0, found: 0, plain: 0, own: 0, missed: [] };
      try {
        await p.goto(u, { waitUntil: 'load', timeout: 45000 }); await wait(1500);
        const tests = await p.evaluate(() => {
          const all = [...document.querySelectorAll('p, li')].filter((x) => x.innerText.trim().split(/\s+/).length > 8 && x.getBoundingClientRect().top + scrollY > innerHeight * 2 && x.getClientRects().length);
          return Array.from({ length: Math.min(8, all.length) }, (_, i) => { const x = all[Math.floor((i + 0.5) * all.length / Math.min(8, all.length))]; x.dataset.lab = i; return i; });
        });
        for (const i of tests) {
          // Half whole paragraphs, half a few words from the middle.
          await p.evaluate((i) => {
            const x = document.querySelector(`[data-lab="${i}"]`), s = getSelection(), r = document.createRange();
            r.selectNodeContents(x); s.removeAllRanges(); s.addRange(r);
            if (i % 2) { s.collapseToStart(); for (let k = 0; k < 3; k++) s.modify('move', 'forward', 'word'); for (let k = 0; k < 5; k++) s.modify('extend', 'forward', 'word'); }
          }, i);
          const c = await apart(p, pickUp);
          if (!c) continue;
          got.tried++;
          const lands = async (link, own) => {
            const q = await context.newPage();
            try {
              await q.goto(link, { waitUntil: 'load', timeout: 45000 }); await wait(1200);
              if (own && !await apart(q, findAgain, c)) { (got.gone ??= []).push(c.text.slice(0, 70)); return false; }
              if (own) await wait(300);
              const start = c.text.split('\n')[0].split(' ').slice(0, 5).join(' ');
              return await q.evaluate((start) => {
                if (scrollY < 50) return false;
                const flat = (t) => t.replace(/\s+/g, ' ');
                const near = [...document.querySelectorAll('p, li, pre, td, dd')].filter((x) => { const b = x.getBoundingClientRect(); return b.bottom > 0 && b.top < innerHeight; });
                return near.some((x) => flat(x.innerText).includes(flat(start)));
              }, start);
            } finally { await q.close(); }
          };
          if (await lands(u, true)) got.own++; else (got.lost ??= []).push(c.text.slice(0, 70));
          if (await lands(linkTo(c))) got.found++;
          else { if (await lands(plainLinkTo(c))) got.plain++; got.missed.push(linkTo(c).split('text=')[1]); }
        }
      } catch (e) { got.error = e.message.split('\n')[0]; } finally { await p.close(); }
      return got;
    }));
    if (!process.argv[3]) writeFileSync(`${OUT}/real.json`, JSON.stringify(report, null, 2));
    console.log(JSON.stringify(report, null, 2));
  }
} finally {
  await morph.close();
  site.close();
}
