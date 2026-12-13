import { chromium } from 'playwright-core';
import { launchMorph } from '../lib/harness.js';
const url = process.argv[2] ?? 'https://www.cnn.com/';
for (const ab of [false, true]) {
  const m = await launchMorph({ ownProfile: true, extraArgs: ab ? [`--adblock=${process.cwd()}/../.cef/lists`] : [] });
  const b = await chromium.connectOverCDP(m.cdpUrl);
  const page = b.contexts()[0].pages()[0];
  const hosts = new Map();
  page.on('request', (r) => { try { const h = new URL(r.url()).hostname; hosts.set(h, (hosts.get(h) ?? 0) + 1); } catch {} });
  await page.goto(url, { waitUntil: 'load', timeout: 90000 }).catch(() => {});
  await new Promise((r) => setTimeout(r, 8000));
  await b.close(); await m.close();
  const third = [...hosts].filter(([h]) => !h.endsWith(new URL(url).hostname.replace(/^www\./, ''))).sort((a, b) => b[1] - a[1]);
  console.log(`\n== adblock ${ab}: ${[...hosts.values()].reduce((a, b) => a + b, 0)} requests, ${third.length} third-party hosts`);
  console.log(third.slice(0, 15).map(([h, n]) => `  ${n}\t${h}`).join('\n'));
  console.log('  shell:', (m.log().match(/morph: adblock.*$/gm) ?? []).join(' | '));
}
