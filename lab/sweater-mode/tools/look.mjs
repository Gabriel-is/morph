// Before and after, off-screen, through the real tool.
//   node lab/sweater-mode/tools/look.mjs <out dir> <name=url or page.html> ...
// LENS=file.css tries an ordinary lens instead of the theme.
// SCROLL=900 looks further down; DARK=1 asks sites for their dark mode.
import { createServer } from 'node:http';
import { mkdirSync, readFileSync, existsSync } from 'node:fs';
import { extname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { launchMorph, connectBridge } from '../../../tests/lib/harness.js';

const PAGES = fileURLToPath(new URL('../pages/', import.meta.url));
const TYPES = { '.html': 'text/html; charset=utf-8', '.css': 'text/css', '.svg': 'image/svg+xml' };
export const serve = () => new Promise((done) => {
  const s = createServer((q, r) => {
    const f = join(PAGES, new URL(q.url, 'http://x').pathname);
    if (!f.startsWith(PAGES) || !existsSync(f)) return r.writeHead(404).end();
    r.writeHead(200, { 'content-type': TYPES[extname(f)] ?? 'text/plain' }).end(readFileSync(f));
  }).listen(0, '127.0.0.1', () => done({ base: `http://127.0.0.1:${s.address().port}/`, close: () => { s.close(); s.closeAllConnections(); } }));
});

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [out, ...wants] = process.argv.slice(2);
  mkdirSync(out, { recursive: true });
  const site = await serve();
  const morph = await launchMorph({ loopback: true });
  const mcp = await connectBridge(morph);
  const pw = await morph.connectPlaywright();
  const page = pw.contexts()[0].pages()[0];
  await page.setViewportSize({ width: 1280, height: 800 });
  if (process.env.DPR) await (await page.context().newCDPSession(page)).send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 800, deviceScaleFactor: +process.env.DPR, mobile: false });
  if (process.env.DARK) await page.emulateMedia({ colorScheme: 'dark' });
  for (const w of wants) {
    const [name, url] = w.includes('=http') ? [w.slice(0, w.indexOf('=')), w.slice(w.indexOf('=') + 1)] : [w.replace('.html', ''), site.base + w];
    try {
      await page.goto(url, { waitUntil: 'domcontentloaded', timeout: 45000 });
      await page.waitForTimeout(url.startsWith(site.base) ? 500 : 4000);
      if (process.env.SCROLL) { await page.evaluate((y) => scrollTo(0, y), +process.env.SCROLL); await page.waitForTimeout(1200); }
      const suffix = process.env.SCROLL ? `-${process.env.SCROLL}` : '';
      await page.screenshot({ path: join(out, `${name}${suffix}-before.png`) });
      const t = Date.now();
      const r = process.env.LENS ? await mcp.tool('apply_lens', { css: readFileSync(process.env.LENS, 'utf8') }) : await mcp.tool('apply_theme', { theme: 'sweater' });
      const ms = Date.now() - t;
      await page.waitForTimeout(1500);
      await page.screenshot({ path: join(out, `${name}${suffix}-after.png`) });
      if (r.hard_to_read) console.log(JSON.stringify(r.hard_to_read));
      console.log(name, r.digest, `${ms} ms`, await page.evaluate(() => ({ elements: document.querySelectorAll('*').length, marked: document.querySelectorAll('[data-morph-yarn]').length, width: document.documentElement.scrollWidth, title: document.title })));
    } catch (e) { console.log(name, 'FAILED', e.message.slice(0, 300)); }
  }
  await pw.close(); await mcp.close(); await morph.close(); site.close();
}
