// What it costs: node lab/sweater-mode/tools/speed.mjs [elements]
// A long page of our own; the theme is kept, so it goes on at page start.
// On and off take turns. Times are medians.
import { createServer } from 'node:http';
import { mkdtempSync, mkdirSync, writeFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { launchMorph } from '../../../tests/lib/harness.js';

const want = +(process.argv[2] ?? 5000), N = 5;
const card = (i) => `<article class="c${i % 4}"><h2><a href="#${i}">Story number ${i}</a></h2><p>Some words about <a href="#x${i}">story ${i}</a> that go on for a line or two so there is text to read here.</p><img src="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='160' height='90'%3E%3Crect width='160' height='90' fill='%23${['a63', '36a', '6a3', 'a83'][i % 4]}'/%3E%3C/svg%3E" width="160" height="90"><div class="row"><button>Save</button><button>Share</button><span>${i} replies</span></div></article>`;
const body = Array.from({ length: Math.ceil(want / 10) }, (_, i) => card(i)).join('');
const html = `<!doctype html><title>Long</title><style>body{font:16px/1.5 sans-serif;margin:0}main{display:grid;grid-template-columns:repeat(3,1fr);gap:16px;padding:16px}article{padding:12px;border:1px solid #ddd;background:#fafafa}.c1{background:#eef4ff}.c2{background:#fff3e8}button{background:#2563eb;color:#fff;border:0;padding:8px 14px}</style><main>${body}</main>`;
const server = createServer((_, r) => r.writeHead(200, { 'content-type': 'text/html' }).end(html)).listen(0, '127.0.0.1');
await new Promise((r) => server.once('listening', r));
const { port } = server.address();
const profile = mkdtempSync(join(tmpdir(), 'morph-speed-'));
mkdirSync(join(profile, 'lenses'));
writeFileSync(join(profile, 'lenses', `127.0.0.1+${port}.json`), JSON.stringify({ version: 1, site: `127.0.0.1:${port}`, calls: [{ theme: 'sweater' }] }));
const morph = await launchMorph({ profileDir: profile, loopback: true });
const pw = await morph.connectPlaywright();
const page = pw.contexts()[0].pages()[0];
await page.setViewportSize({ width: 1280, height: 800 });
const top = await pw.newBrowserCDPSession();
// Processor time of all of Morph's processes, in ms: drawing isn't on the page's own thread.
const cpu = async () => (await top.send('SystemInfo.getProcessInfo')).processInfo.reduce((n, p) => n + p.cpuTime * 1000, 0);
const got = { off: [], on: [] };
await page.addInitScript(() => { window.long = []; new PerformanceObserver((l) => window.long.push(...l.getEntries().map((e) => e.duration))).observe({ type: 'longtask', buffered: true }); const w = () => { const n = document.querySelectorAll('[data-morph-yarn]').length; if (n !== window.n) { window.n = n; window.dressed = performance.now(); } if (performance.now() < 2500) requestAnimationFrame(w); }; w(); }).catch(() => {});
for (let i = 0; i < N * 2; i++) {
  const on = i % 2 === 1; // localhost is the same page without the theme
  await page.goto(`http://${on ? '127.0.0.1' : 'localhost'}:${port}/`, { waitUntil: 'load' });
  await page.waitForTimeout(2200);
  const before = await cpu();
  const row = await page.evaluate(async () => {
    const paint = performance.getEntriesByName('first-contentful-paint')[0]?.startTime ?? null;
    const load = performance.getEntriesByType('navigation')[0].loadEventEnd;
    const gaps = []; let last = performance.now();
    for (let f = 0; f < 60; f++) { scrollBy(0, 160); await new Promise((r) => requestAnimationFrame(r)); const t = performance.now(); gaps.push(t - last); last = t; }
    gaps.sort((a, b) => a - b);
    return { elements: document.querySelectorAll('*').length, marked: document.querySelectorAll('[data-morph-yarn]').length, paint, load, frame: gaps[30], slowest: gaps[57], dressed: window.n ? window.dressed : null, longest: Math.max(0, ...window.long) };
  });
  got[on ? 'on' : 'off'].push({ ...row, scrollCpu: (await cpu()) - before });
}
const mid = (rs, k) => { const v = rs.map((r) => r[k]).filter((x) => x !== null).sort((a, b) => a - b); return v.length ? +v[v.length >> 1].toFixed(1) : null; };
for (const k of ['off', 'on']) console.log(k.padEnd(4), JSON.stringify(Object.fromEntries(['elements', 'marked', 'paint', 'load', 'dressed', 'longest', 'frame', 'slowest', 'scrollCpu'].map((f) => [f, mid(got[k], f)]))));
await pw.close(); await morph.close(); server.close(); server.closeAllConnections();
rmSync(profile, { recursive: true, force: true });
