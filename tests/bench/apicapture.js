// Lab demo: discover a site's JSON API from network traffic, then call it directly.
import { chromium } from 'playwright-core';
import { tokens } from '../lib/metrics.js';
const b = await chromium.connectOverCDP('http://127.0.0.1:9222');
const page = b.contexts()[0].pages().find((p) => p.url().includes('wikipedia.org'));
await page.goto('https://en.wikipedia.org/wiki/Main_Page');
const seen = new Map();
page.on('response', async (r) => {
  const ct = r.headers()['content-type'] || '';
  if (ct.includes('json') && !seen.has(r.url().split('?')[0])) seen.set(r.url().split('?')[0], r.url());
});
await page.locator('input[name="search"]').first().click();
await page.keyboard.type('Rust programming', { delay: 60 });
await page.waitForTimeout(2000);
await page.keyboard.press('Escape');
console.log('JSON endpoints the page called while typing:');
for (const u of seen.values()) console.log('  ', u.length > 140 ? u.slice(0, 140) + '…' : u);
// Call the search endpoint ourselves, from the page context (same cookies/origin).
const data = await page.evaluate(async () => {
  const r = await fetch('/w/rest.php/v1/search/title?q=Chromium%20Embedded&limit=5');
  return r.json();
});
const compact = data.pages.map((p) => `${p.title} — ${p.description ?? ''}`).join('\n');
console.log('\nDirect API call result (no clicking):\n' + compact);
console.log(`\ntokens: raw JSON ${tokens(JSON.stringify(data))}, compact ${tokens(compact)}`);
// Whole article as data, no page driving:
const sum = await page.evaluate(async () => (await fetch('/api/rest_v1/page/summary/Chromium_Embedded_Framework')).json());
console.log(`\nArticle summary via API (${tokens(sum.extract)} tokens):\n${sum.extract}`);
await b.close();
