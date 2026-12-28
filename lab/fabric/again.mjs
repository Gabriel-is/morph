// Does the shipped theme hold when the window changes? How many headings near the top are drawn, and why aren't the rest?
//   node lab/fabric/again.mjs <folder for pictures> <url> [url...]
import { createRequire } from 'node:module';
import { mkdirSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { contrast, lost } from '../../tests/lib/contrast.js';
const root = fileURLToPath(new URL('../../', import.meta.url)), at = root + 'crates/lens/src/sweater/';
const { chromium } = createRequire(root + 'tests/')('playwright-core');
const [out, ...urls] = process.argv.slice(2);
mkdirSync(out, { recursive: true });
const tiles = Object.fromEntries(['knit', 'fine', 'rib'].map((k) => [k, readFileSync(`${at}${k}.webp`).toString('base64')]));
const js = `globalThis.th = (${readFileSync(at + 'sweater.js', 'utf8')})(globalThis.st = { sheets: [] }, ${JSON.stringify(tiles)}, ${readFileSync(at + 'yarn.js', 'utf8').replace(/;\s*$/, '')}); 0`;
const b = await chromium.launch({ channel: 'chrome', headless: true });
await Promise.all(urls.map(async (url) => {
  const ctx = await b.newContext({ viewport: { width: 1360, height: 900 }, reducedMotion: 'reduce' }), p = await ctx.newPage(), name = new URL(url).hostname;
  try {
    await p.goto(url, { waitUntil: 'domcontentloaded', timeout: 30000 });
    await p.waitForTimeout(3000);
    const before = await contrast(p);
    const cdp = await ctx.newCDPSession(p), { frameTree } = await cdp.send('Page.getFrameTree');
    const { executionContextId: contextId } = await cdp.send('Page.createIsolatedWorld', { frameId: frameTree.frame.id, worldName: 'try' });
    const run = async (expression) => { const r = await cdp.send('Runtime.evaluate', { expression, contextId, returnByValue: true }); if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description); return r.result.value; };
    const state = () => p.evaluate(() => { const hs = [...document.querySelectorAll('h1, h2, h3, h4')].filter((h) => { const r = h.getBoundingClientRect(); return r.width > 20 && r.height > 10 && r.top < 1300 && r.bottom > 0 && parseFloat(getComputedStyle(h).fontSize) >= 19; }); const has = (h) => /url/.test(getComputedStyle(h).borderImageSource); return { ground: getComputedStyle(document.documentElement).backgroundColor, knit: /url/.test(getComputedStyle(document.documentElement).backgroundImage), pieces: document.querySelectorAll('[data-morph-yarn~="piece"]').length, drawn: hs.filter(has).length, plain: hs.filter((h) => !has(h)).map((h) => h.textContent.trim().slice(0, 40)) }; });
    await run(js);
    await p.waitForTimeout(4000);
    console.log(name, 'on     ', JSON.stringify(await state()), 'uncut:', await run('th.uncut'));
    const bad = lost(before, await contrast(p)).length;
    await p.setViewportSize({ width: 1240, height: 880 });
    await p.waitForTimeout(4000);
    console.log(name, 'resized', JSON.stringify(await state()), 'lost text:', bad);
    await p.screenshot({ path: `${out}/${name}-resized.png`, scale: 'css' });
    await run('th.stop()');
    console.log(name, 'marks left', await p.evaluate(() => document.querySelectorAll('[data-morph-yarn]').length));
  } catch (e) { console.log(name, 'FAILED', String(e).slice(0, 200)); }
  await ctx.close();
}));
await b.close();
