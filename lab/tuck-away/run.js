// node lab/tuck-away/run.js [real]     needs MORPH_BIN
// Made-up sites by default. "real" opens public pages, for honest memory
// figures and summaries. An off-screen Morph with a throwaway profile.
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { launchMorph } from '../../tests/lib/harness.js';
import { memory } from './memory.js';
import { siteOf, tuck, untuck } from './ball.js';

const HERE = import.meta.dirname;
const OUT = `${HERE}/shots`;
mkdirSync(OUT, { recursive: true });
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

const REAL = {
  'Bread': ['https://en.wikipedia.org/wiki/Sourdough', 'https://en.wikipedia.org/wiki/Baker%27s_yeast', 'https://en.wikipedia.org/wiki/Gluten', 'https://www.kingarthurbaking.com/recipes/sourdough-starter-recipe', 'https://www.theperfectloaf.com/beginners-sourdough-bread/'],
  'Browser work': ['https://developer.mozilla.org/en-US/docs/Web/API/Page_Visibility_API', 'https://developer.mozilla.org/en-US/docs/Web/API/History_API', 'https://github.com/chromiumembedded/cef', 'https://github.com/brave/adblock-rust', 'https://en.wikipedia.org/wiki/Chromium_(web_browser)', 'https://en.wikipedia.org/wiki/WebKit'],
};

const settled = async (pid) => { await wait(4000); return memory(pid); };

// ---- Made-up sites ----
const pages = createServer((req, res) => {
  const u = new URL(req.url, 'http://x');
  const t = u.searchParams.get('t') ?? 'Page';
  res.writeHead(200, { 'content-type': 'text/html' }).end(`<!doctype html><title>${t}</title><h1>${t}</h1>
    <form><input name="note"><input type="password" name="pw"><input autocomplete="cc-number" name="card"><input type="checkbox" name="box"><select name="pick"><option>one<option>two</select><textarea name="long"></textarea></form>
    <div style="height:5000px"></div><p id="end">end</p>`);
});
await new Promise((r) => pages.listen(0, '127.0.0.1', r));

const real = process.argv[2] === 'real';
const morph = await launchMorph({ loopback: true, extraArgs: ['--host-resolver-rules=MAP *.test 127.0.0.1'] });
const report = {};
try {
  const context = (await morph.connectPlaywright()).contexts()[0];
  const keep = context.pages()[0]; // Morph ends with its last tab
  const base = `http://notes.test:${pages.address().port}/`;
  const empty = await settled(morph.proc.pid);
  report.empty = empty;

  const sets = real ? REAL : {
    'Trip': ['Trains to Lisbon', 'Lisbon hotels', 'Lisbon in three days'].map((t) => `${base}?t=${encodeURIComponent(t)}`),
    'Garden': ['Tomato seedlings', 'When to plant tomato seedlings', 'Raised beds'].map((t) => `${base}?t=${encodeURIComponent(t)}`),
  };
  const open = {};
  for (const [name, urls] of Object.entries(sets)) {
    open[name] = await Promise.all(urls.map(async (u) => { const p = await context.newPage(); await p.goto(u, { waitUntil: 'load', timeout: 45000 }).catch((e) => console.log(`${u}: ${e.message.split('\n')[0]}`)); return p; }));
  }

  if (!real) {
    const p = open.Trip[0];
    await p.goto(`${base}?t=Second`);
    await p.fill('[name=note]', 'window seat');
    await p.fill('[name=pw]', 'hunter2');
    await p.fill('[name=card]', '4111111111111111');
    await p.fill('[name=long]', 'two\nlines');
    await p.check('[name=box]');
    await p.selectOption('[name=pick]', 'two');
    await p.evaluate(() => scrollTo(0, 1234));
  }

  if (real) for (const p of Object.values(open).flat()) await p.evaluate(() => scrollTo(0, 2000)).catch(() => {});

  report.open = await settled(morph.proc.pid);
  const began = performance.now();
  const balls = [];
  for (const [name, ps] of Object.entries(open)) balls.push(await tuck(ps, name));
  report.tuckMs = Math.round(performance.now() - began);
  report.tucked = await settled(morph.proc.pid);
  if (real) { await wait(15000); report.tuckedLater = memory(morph.proc.pid); }
  report.bytes = JSON.stringify(balls).length;
  for (const b of balls) for (const t of b.tabs) t.siteName = siteOf(t);
  report.summaries = balls.map((b) => ({ name: b.name, ...b.summary }));

  // ---- The shelf ----
  const said = [];
  await keep.setViewportSize({ width: 900, height: 620 });
  await keep.exposeFunction('tuck', (s) => { said.push(JSON.parse(s)); });
  await keep.setContent(readFileSync(`${HERE}/shelf.html`, 'utf8'));
  await keep.evaluate((b) => { globalThis.balls = b; draw(); }, balls);
  const shot = (n) => keep.screenshot({ path: `${OUT}/${real ? 'real-' : ''}${n}.png` });
  for (const say of ['count', 'kinds', 'topics']) { await keep.check(`[value=${say}]`, { force: true }); await shot(say); }
  await keep.click('.ball');
  await shot('inside');
  await keep.click('.all');
  assert.deepEqual(said, [{ ball: balls[0].name }]);

  // ---- Open it again ----
  const again = performance.now();
  const back = await Promise.all(balls[0].tabs.map((t) => untuck(context, t)));
  report.untuckMs = Math.round(performance.now() - again);
  report.scrollBack = await Promise.all(back.map((p, i) => p.evaluate(() => Math.round(scrollY)).then((y) => [Math.round(balls[0].tabs[i].scroll[1]), y])));
  if (!real) {
    const p = back[0];
    const now = await p.evaluate(() => ({ ...Object.fromEntries(new FormData(document.forms[0])), y: scrollY }));
    assert.deepEqual(now, { note: 'window seat', pw: '', card: '', box: 'on', pick: 'two', long: 'two\nlines', y: 1234 });
    assert.ok(!/hunter2|4111/.test(JSON.stringify(balls)), 'nothing secret is kept');
    assert.equal(balls[0].tabs[0].before.length, 1, 'the page before is noted');
    assert.deepEqual(balls.map((b) => b.summary.topics), ['lisbon (2), and 1 other', 'tomato seedlings (2), and 1 other']);
  }
  await Promise.all(back.map((p) => p.close()));

  // ---- What if the tabs stayed, asleep? ----
  const before = await settled(morph.proc.pid);
  const blanks = await Promise.all(Array.from({ length: 10 }, () => context.newPage()));
  const with10 = await settled(morph.proc.pid);
  report.emptyTabMb = (with10.mb - before.mb) / 10;
  await Promise.all(blanks.map((p) => p.close()));
  if (real) writeFileSync(`${OUT}/real.json`, JSON.stringify(report, null, 2));
} finally {
  await morph.close();
  pages.close();
}
console.log(JSON.stringify(report, null, 2));
