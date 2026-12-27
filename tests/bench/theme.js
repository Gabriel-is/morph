// Is a page still readable in a theme? Off-screen, through the real tool:
//   node tests/bench/theme.js https://en.wikipedia.org/wiki/Knitting [more urls]
// SHOTS=dir also saves before and after pictures; SCROLL=900 looks further down;
// DARK=1 asks sites for their dark mode.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { launchMorph, connectBridge } from '../lib/harness.js';
import { contrast, lost } from '../lib/contrast.js';

const { SHOTS, SCROLL, DARK } = process.env;
if (SHOTS) mkdirSync(SHOTS, { recursive: true });
const morph = await launchMorph({ loopback: true, extraArgs: ['--themes'] });
const mcp = await connectBridge(morph);
const pw = await morph.connectPlaywright();
const page = pw.contexts()[0].pages()[0];
await page.setViewportSize({ width: 1280, height: 800 });
if (DARK) await page.emulateMedia({ colorScheme: 'dark' });
const sum = (l) => { const w = l.map((t) => t.worst).sort((a, b) => a - b); return `${l.length} texts, ${l.filter((t) => !t.enough).length} low, median ${w[w.length >> 1]}`; };
for (const url of process.argv.slice(2)) {
  const name = new URL(url).hostname;
  const shot = async (when) => { if (SHOTS) writeFileSync(join(SHOTS, `${name}${SCROLL ? `-${SCROLL}` : ''}${DARK ? '-dark' : ''}-${when}.png`), await page.screenshot()); };
  try {
    await page.goto(url, { waitUntil: 'domcontentloaded', timeout: 45000 });
    await page.waitForTimeout(4000);
    if (SCROLL) { await page.evaluate((y) => scrollTo(0, y), +SCROLL); await page.waitForTimeout(1500); }
    await shot('before');
    const before = await contrast(page), wide = await page.evaluate(() => document.documentElement.scrollWidth);
    await mcp.tool('apply_theme', { theme: 'sweater', observe: 'none' });
    await page.waitForTimeout(2000);
    const after = await contrast(page), gone = lost(before, after), more = await page.evaluate(() => document.documentElement.scrollWidth) - wide;
    await shot('after');
    const [elements, colours] = await page.evaluate(() => { const all = new Set(); for (const e of document.querySelectorAll('[data-morph-yarn]')) for (const m of e.dataset.morphYarn.split(' ')) if (/\d$/.test(m)) all.add(m); return [document.querySelectorAll('*').length, all.size]; });
    console.log(`\n${name} (${elements} elements, ${colours} rules)\n  before: ${sum(before)}\n  after:  ${sum(after)}${more > 0 ? `\n  ${more} px wider` : ''}`);
    for (const t of gone) console.log('  lost:', JSON.stringify(t));
    const was = new Set(before.map((t) => t.id));
    for (const t of after) if (!t.enough && !was.has(t.id)) console.log('  low, not there before:', JSON.stringify(t));
  } catch (e) { console.log(`\n${name} FAILED: ${e.message.slice(0, 300)}`); }
}
await pw.close(); await mcp.close(); await morph.close();
