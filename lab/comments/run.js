// MORPH_BIN=... node lab/comments/run.js [real]
// A made-up page by default, with checks and pictures. "real" reads public
// comment sections and prints counts only: no one's words are saved.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { appendFileSync, mkdirSync, readFileSync } from 'node:fs';
import { createInterface } from 'node:readline';
import { launchMorph } from '../../tests/lib/harness.js';
import { SITES, apply, read } from './filter.js';

const HERE = import.meta.dirname, OUT = `${HERE}/shots`;
mkdirSync(OUT, { recursive: true });
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

const sorter = spawn(`${HERE}/sort`, { stdio: ['pipe', 'pipe', 'inherit'] });
const waiting = new Map();
createInterface({ input: sorter.stdout }).on('line', (l) => { const a = JSON.parse(l); waiting.get(a.id)(a); });
const sort = (c) => new Promise((r) => { waiting.set(c.id, r); sorter.stdin.write(`${JSON.stringify(c)}\n`); });

/** Every page keeps one world of its own, where its scripts can't look. */
async function worldOf(page) {
  const cdp = await page.context().newCDPSession(page);
  const { frameTree } = await cdp.send('Page.getFrameTree');
  const { executionContextId } = await cdp.send('Page.createIsolatedWorld', { frameId: frameTree.frame.id, worldName: 'comments' });
  return async (fn, ...args) => {
    const r = await cdp.send('Runtime.evaluate', { contextId: executionContextId, expression: `(${fn})(...${JSON.stringify(args)})`, returnByValue: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
    return r.result.value;
  };
}

/** Reads, sorts and hides. The ones already sorted don't wait for the rest. */
async function filter(run, host, most = Infinity) {
  const t = Date.now();
  const all = (await run(read, SITES[host].text)).slice(0, most), answers = [];
  let first, said;
  for (const c of all) {
    const a = await sort(c);
    answers.push(a);
    said = await run(apply, [a]);
    first ??= Date.now() - t;
  }
  return { all, answers, said, first, took: Date.now() - t };
}

const known = JSON.parse(readFileSync(`${HERE}/known.json`, 'utf8'));
const pick = [0, 20, 16, 40, 2, 34, 15, 41, 6, 17, 7, 24];
const names = ['ada', 'bo', 'olena', 'cy', 'dee', 'max', 'iryna', 'win4u', 'eli', 'sol', 'fay', 'gus'];
const site = createServer((_, res) => res.writeHead(200, { 'content-type': 'text/html' }).end(`<!doctype html><meta charset=utf-8><title>Comments</title>
<style>body{font:16px/1.5 system-ui;max-width:680px;margin:24px auto;padding:0 16px}.comment{border-top:1px solid #ddd;padding:10px 0}.comment.reply{margin-left:36px}b{font-size:14px}p{margin:2px 0}</style>
<h2 id="comments">12 comments</h2>${pick.map((k, i) => `<div class="comment${i % 3 === 2 ? ' reply' : ''}"><b>${names[i]}</b><p id="c${i}">${known[k][1].replace(/</g, '&lt;')}</p></div>`).join('')}`));
await new Promise((r) => site.listen(0, '127.0.0.1', r));

const morph = await launchMorph({ loopback: true, extraArgs: ['--mute-audio', '--host-resolver-rules=MAP *.test 127.0.0.1'] });
try {
  const page = (await morph.connectPlaywright()).contexts()[0].pages()[0];
  if (process.argv[2] !== 'real') {
    await page.setViewportSize({ width: 760, height: 780 });
    await page.goto(`http://comments.test:${site.address().port}/`);
    await page.screenshot({ path: `${OUT}/before.png` });
    const run = await worldOf(page);
    const r = await filter(run, 'comments.test');
    console.log(r.said, `| first after ${r.first} ms, all after ${r.took} ms`);
    const shown = (i) => page.evaluate((i) => document.getElementById(`c${i}`).checkVisibility(), i);
    await page.screenshot({ path: `${OUT}/hidden.png` });
    assert.match(r.said, /^5 of 12 hidden: 3 unkind, 2 spam$/);
    for (const [i, k] of pick.entries()) {
      const translated = [16, 34, 15, 17].includes(k);
      assert.equal(await shown(i), known[k][0] === 'fine' && !translated, known[k][1]);
    }
    assert.equal(await page.locator('.comment b').count(), 12, 'every comment keeps its place');
    // The page can't open it, or learn what you peek at, by clicking for you.
    await page.evaluate(() => { for (const b of document.querySelectorAll('.comment button')) b.click(); });
    assert.equal(await shown(1), false);
    await page.mouse.click(760 - 16 - 14 - 25, 780 - 16 - 20);
    await wait(100);
    assert.equal(await shown(1), true, 'peek');
    await page.screenshot({ path: `${OUT}/peek.png` });
    await page.mouse.click(760 - 16 - 14 - 25, 780 - 16 - 20);
    await wait(100);
    assert.equal(await shown(1), false, 'and hidden again');
    await page.locator('#c1').locator('xpath=preceding-sibling::button').click();
    assert.equal(await shown(1), true, 'one at a time');
    assert.equal(await shown(3), false);
    const uk = page.locator('#c2').locator('xpath=preceding-sibling::div');
    assert.equal(await uk.evaluate((e) => getComputedStyle(e).fontStyle), 'italic');
    assert.equal(await uk.getAttribute('title'), known[16][1], 'hovering shows the original');
    await uk.locator('button').click();
    assert.equal(await shown(2), true, 'one click undoes the translation');
    assert.equal((await run(read, SITES['comments.test'].text)).length, 0, 'nothing is sorted twice');
    console.log('all checks passed');
  } else {
    await page.setViewportSize({ width: 1280, height: 1000 });
    for (const [u, scrolls] of process.argv.slice(3).map((a) => [a, a.includes('youtube') ? 8 : 0])) {
      await page.goto(u, { waitUntil: 'domcontentloaded', timeout: 45000 });
      await wait(3000);
      for (let i = 0; i < scrolls; i++) { await page.mouse.wheel(0, 1500); await wait(1500); }
      const r = await filter(await worldOf(page), new URL(page.url()).host, 120);
      const by = (k) => Object.entries(Object.groupBy(r.answers, (a) => a[k])).map(([v, l]) => `${v} ${l.length}`).join(', ');
      const mid = (k) => r.answers.map((a) => a[k]).filter(Boolean).sort((a, b) => a - b).at(r.answers.filter((a) => a[k]).length >> 1);
      const long = r.all.map((c) => c.text.length).sort((a, b) => a - b)[r.all.length >> 1];
      console.log(`\n${new URL(u).host}: ${r.all.length} comments (middle length ${long}), ${by('kind')} | languages: ${by('lang')} | first ${r.first} ms, all ${(r.took / 1000).toFixed(1)} s, sorting ${mid('ms')} ms, translating ${mid('translateMs') ?? '-'} ms`);
      // Only in a temp folder, to compare ways of sorting without loading the site again.
      if (process.env.DUMP) appendFileSync(process.env.DUMP, r.all.map((c) => `${JSON.stringify({ site: new URL(u).host, text: c.text })}\n`).join(''));
      // Only on this screen, to judge the sorting by hand.
      if (process.env.SHOW) for (const [i, a] of r.answers.entries()) if (a.kind !== 'fine' || process.env.SHOW === 'all') console.log(`  [${a.kind}] ${(a.english ?? r.all[i].text).replace(/\s+/g, ' ').slice(0, 220)}`);
    }
  }
} finally {
  await morph.close();
  sorter.stdin.end();
  site.close();
}
