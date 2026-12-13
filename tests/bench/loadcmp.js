// Lab: cold-load a heavy page in Chrome vs Morph vs Morph+blocking. node bench/loadcmp.js [url]
import { spawn } from 'node:child_process';
import { mkdtempSync, rmSync, readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { chromium } from 'playwright-core';
import { launchMorph } from '../lib/harness.js';
const URL_ = process.argv[2] ?? 'https://www.cnn.com/';
const domains = JSON.parse(readFileSync('/tmp/morph-blockdomains.json', 'utf8'));
const patterns = domains.flatMap((d) => [`*://${d}/*`, `*.${d}/*`]);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function launchChrome() {
  const dir = mkdtempSync(join(tmpdir(), 'morph-chromecmp-'));
  const port = 9400 + Math.floor(Math.random() * 400);
  const p = spawn('/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', [`--remote-debugging-port=${port}`, `--user-data-dir=${dir}`, '--headless=new', '--no-first-run', '--no-default-browser-check', '--use-mock-keychain', '--window-size=1280,800', 'about:blank'], { stdio: 'ignore' });
  for (let i = 0; i < 50; i++) { try { if ((await fetch(`http://127.0.0.1:${port}/json/version`)).ok) break; } catch {} await sleep(200); }
  return { cdpUrl: `http://127.0.0.1:${port}`, close: async () => { p.kill('SIGTERM'); await sleep(1500); rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }); } };
}

async function run(kind) {
  const inst = kind === 'chrome' ? await launchChrome() : await launchMorph({ ownProfile: true, extraArgs: kind === 'morph+adblock' ? [`--adblock=${process.cwd()}/../.cef/lists`] : [] });
  const b = await chromium.connectOverCDP(inst.cdpUrl);
  const page = b.contexts()[0].pages().find((x) => x.url() === 'about:blank') ?? b.contexts()[0].pages()[0];
  let blocked = 0;
  const cdp = await page.context().newCDPSession(page);
  await cdp.send('Network.enable');
  cdp.on('Network.loadingFailed', (e) => { if (e.blockedReason) blocked++; });
  if (kind === 'morph+block') await cdp.send('Network.setBlockedURLs', { urls: patterns });
  const t0 = performance.now();
  await page.goto(URL_, { waitUntil: 'load', timeout: 90000 }).catch((e) => console.log(kind, 'goto:', e.message.split('\n')[0]));
  const load = Math.round(performance.now() - t0);
  await sleep(5000); // let late ads/trackers arrive
  const m = await page.evaluate(() => {
    const nav = performance.getEntriesByType('navigation')[0];
    const res = performance.getEntriesByType('resource');
    return { dcl: Math.round(nav.domContentLoadedEventEnd), requests: res.length + 1,
      kb: Math.round((res.reduce((s, r) => s + (r.transferSize || 0), 0) + (nav.transferSize || 0)) / 1024),
      heapMB: Math.round((performance.memory?.usedJSHeapSize ?? 0) / 1048576) };
  });
  await b.close(); await inst.close();
  const shell = kind.startsWith('morph') ? (inst.log().match(/adblock blocked (\d+) of (\d+)/) ?? []) : [];
  return { kind, load, ...m, blocked: shell[1] ? Number(shell[1]) : blocked };
}

const KINDS = ['chrome', 'morph', 'morph+adblock'];
const out = [];
for (let i = 0; i < 3; i++) for (const k of KINDS) { const r = await run(k); out.push(r); console.log(JSON.stringify(r)); }
const med = (k, f) => { const v = out.filter((r) => r.kind === k).map((r) => r[f]).sort((a, b) => a - b); return v[1]; };
console.log(`\nmedian of 3 on ${URL_}`);
for (const k of KINDS) console.log(`${k.padEnd(12)} load ${med(k, 'load')}ms  DCL ${med(k, 'dcl')}ms  requests ${med(k, 'requests')}  transferred ${med(k, 'kb')}KB  JS heap ${med(k, 'heapMB')}MB  blocked ${med(k, 'blocked')}`);
