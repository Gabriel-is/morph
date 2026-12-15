import { chromium } from 'playwright-core';
import { launchMorph, serveFixtures } from '../lib/harness.js';
const site = await serveFixtures();
const m = await launchMorph({ url: site.url('replacestate.html') });
const b = await chromium.connectOverCDP(m.cdpUrl);
const p = b.contexts()[0].pages().find((x) => x.url().includes('replacestate'));
const s = await p.context().newCDPSession(p);
await s.send('Page.enable');
for (const ev of ['frameRequestedNavigation', 'frameStartedNavigating', 'frameStartedLoading', 'frameNavigated', 'navigatedWithinDocument', 'frameStoppedLoading', 'loadEventFired'])
  s.on('Page.' + ev, (e) => console.log(ev, JSON.stringify({ url: e.url ?? e.frame?.url, type: e.navigationType, reason: e.reason })));
await p.evaluate(() => document.querySelector('a').scrollIntoView()); await new Promise(r=>setTimeout(r,50)); console.log('--- click'); await p.click('text=Next chapter');
await new Promise((r) => setTimeout(r, 800));
await b.close(); await m.close(); await site.close();
