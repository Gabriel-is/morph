// The shipped theme on real pages without building Morph, all at once:
//   node lab/fabric/try.mjs <folder for pictures> <url> [url...]
// SCROLL=900 looks further down, DARK=1 asks for dark mode, WIDTH=1360.
import { createRequire } from 'node:module';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { contrast, lost } from '../../tests/lib/contrast.js';
const root = fileURLToPath(new URL('../../', import.meta.url)), at = root + 'crates/lens/src/sweater/';
const { chromium } = createRequire(root + 'tests/')('playwright-core');
const [out, ...urls] = process.argv.slice(2), { SCROLL, DARK, WIDTH = 1360, RAW } = process.env;
mkdirSync(out, { recursive: true });
const tiles = Object.fromEntries(['knit', 'fine', 'rib'].map((k) => [k, readFileSync(`${at}${k}.webp`).toString('base64')]));
const js = `globalThis.th = (${readFileSync(at + 'sweater.js', 'utf8')})(globalThis.st = { sheets: [] }, ${JSON.stringify(tiles)}, ${readFileSync(at + 'yarn.js', 'utf8').replace(/;\s*$/, '')})`;
const b = await chromium.launch({ ...(process.env.CHROME ? { executablePath: process.env.CHROME } : { channel: 'chrome' }), headless: true });
await Promise.all(urls.map(async (url) => {
  const name = url.startsWith('file:') ? url.split('/').pop() : new URL(url).hostname + (url.length > 60 ? url.length : ''), say = [];
  const ctx = await b.newContext({ viewport: { width: +WIDTH, height: 900 }, deviceScaleFactor: 2, colorScheme: DARK ? 'dark' : 'light', reducedMotion: process.env.FILM ? 'no-preference' : 'reduce' }), p = await ctx.newPage();
  try {
    await p.goto(url, { waitUntil: 'domcontentloaded', timeout: 30000 });
    await p.waitForTimeout(3000);
    if (SCROLL) { await p.evaluate((y) => scrollTo(0, y), +SCROLL); await p.waitForTimeout(700); }
    const shot = async (w) => writeFileSync(`${out}/${name}-${w}.png`, await p.screenshot({ scale: RAW ? 'device' : 'css' }));
    await shot('before');
    const before = await contrast(p), html = await p.evaluate(() => document.documentElement.outerHTML), wide = await p.evaluate(() => document.documentElement.scrollWidth);
    const cdp = await ctx.newCDPSession(p), errors = [];
    await cdp.send('Runtime.enable');
    cdp.on('Runtime.exceptionThrown', (e) => errors.push((e.exceptionDetails.exception?.description ?? e.exceptionDetails.text).slice(0, 300)));
    const { frameTree } = await cdp.send('Page.getFrameTree');
    const { executionContextId: contextId } = await cdp.send('Page.createIsolatedWorld', { frameId: frameTree.frame.id, worldName: 'try' });
    const run = async (expression) => { const r = await cdp.send('Runtime.evaluate', { expression, contextId, awaitPromise: true, returnByValue: true }); if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text); return r.result.value; };
    await run(`globalThis.long = []; new PerformanceObserver((l) => { for (const e of l.getEntries()) long.push(Math.round(e.duration)); }).observe({ entryTypes: ['longtask'] }); const t0 = performance.now(); ${js}; globalThis.first = Math.round(performance.now() - t0); 0`);
    if (process.env.FILM) { // frames at real speed, as fast as pictures can be taken
      const t = Date.now(); let i = 0;
      const client = await ctx.newCDPSession(p); const frames = [];
      client.on('Page.screencastFrame', (e) => { frames.push([Date.now() - t, e.data]); client.send('Page.screencastFrameAck', { sessionId: e.sessionId }).catch(() => {}); });
      await client.send('Page.startScreencast', { format: 'jpeg', quality: 85 });
      await p.waitForTimeout(5000);
      await client.send('Page.stopScreencast');
      mkdirSync(`${out}/${name}`, { recursive: true });
      for (const [ms, d] of frames) writeFileSync(`${out}/${name}/${String(i++).padStart(3, '0')}-${ms}.jpg`, Buffer.from(d, 'base64'));
      say.push(`${frames.length} frames`);
    }
    await p.waitForTimeout(6000);
    await shot('after');
    const long = await run('JSON.stringify(long)');
    const after = await contrast(p), gone = lost(before, after);
    say.push(`first ${await run('first')} ms, long tasks ${long}, ${await p.evaluate(() => ['clear', 'piece', 'collar', 'pic', 'pics'].map((k) => `${k} ${document.querySelectorAll(`[data-morph-yarn~=${k}]`).length}`).join(', ') + `, headings ${document.querySelectorAll('[data-morph-yarn*=" w"]').length}`)}, ${await run('th.uncut') ? `NOT CUT (${await run('th.uncut')}), ` : ''}${after.length} texts, ${after.filter((t) => !t.enough).length} low (before ${before.filter((t) => !t.enough).length})`);
    for (const t of gone) say.push('  lost: ' + JSON.stringify(t));
    const more = await p.evaluate(() => document.documentElement.scrollWidth) - wide;
    if (more > 0) say.push(`  ${more} px wider`);
    await run('th.stop()');
    const left = await p.evaluate(() => document.querySelectorAll('[data-morph-yarn]').length);
    if (left || (await p.evaluate(() => document.documentElement.outerHTML)) !== html) say.push(`  not the same page afterwards (${left} marks left; a live page may have changed itself)`);
    for (const e of new Set(errors)) if (/isolat|try|sweater|yarn/i.test(e)) say.push('  error: ' + e);
  } catch (e) { say.push('FAILED ' + e.message.slice(0, 400)); }
  console.log(`${name}: ${say.join('\n')}`);
  await ctx.close();
}));
await b.close();
