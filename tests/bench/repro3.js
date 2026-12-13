import { chromium } from 'playwright-core';
import { launchMorph, serveFixtures } from '../lib/harness.js';
const site = await serveFixtures();
const morph = await launchMorph({ url: site.url('anchors.html') });
const b = await chromium.connectOverCDP(morph.cdpUrl);
const page = b.contexts()[0].pages().find((p) => p.url().startsWith(site.base));
const s = await page.context().newCDPSession(page);
await page.evaluate(() => { location.hash = 'pricing'; });
const { root } = await s.send('DOM.getDocument');
const { nodeId } = await s.send('DOM.querySelector', { nodeId: root.nodeId, selector: 'button' });
await s.send('DOM.scrollIntoViewIfNeeded', { nodeId });
console.log('quads', JSON.stringify((await s.send('DOM.getContentQuads', { nodeId })).quads));
const m = await s.send('Page.getLayoutMetrics');
console.log('vv', JSON.stringify(m.cssVisualViewport), 'layout', JSON.stringify(m.cssLayoutViewport));
console.log('inner', await page.evaluate(() => [innerWidth, innerHeight, scrollY, document.documentElement.scrollHeight]));
for (const y of [10, 400, 790]) { try { console.log(y, JSON.stringify(await s.send('DOM.getNodeForLocation', { x: 50, y }))); } catch (e) { console.log(y, e.message); } }
await b.close(); await morph.close(); await site.close();
