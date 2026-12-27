// Parts of Chromium with known critical holes stay off until a CEF release has
// the fixes (docs/design/security.md, "Behind Chrome's fixes").
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { launchMorph, serveFixtures } from '../lib/harness.js';

async function parts(t, extraArgs) {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('hello.html'), loopback: true, extraArgs });
  t.after(() => morph.close());
  const pw = await morph.connectPlaywright();
  t.after(() => pw.close());
  const page = pw.contexts()[0].pages()[0];
  await page.waitForLoadState('load');
  const found = await page.evaluate(async () => ({
    webgpu: Boolean(await navigator.gpu?.requestAdapter()),
    barcodes: 'BarcodeDetector' in window,
    webgl: Boolean(document.createElement('canvas').getContext('webgl')),
  }));
  await page.evaluate(() => { window.left = 'alive'; });
  await page.goto(site.url('second.html'));
  await page.evaluate(() => history.back());
  // A page Chromium kept comes back without loading, so there's no load to wait for.
  await page.waitForURL(site.url('hello.html'), { waitUntil: 'commit' });
  await page.waitForFunction(() => document.readyState === 'complete');
  found.kept = await page.evaluate(() => window.left === 'alive');
  return found;
}

test('WebGPU, barcode detection and the back/forward cache are off; WebGL still works', async (t) => {
  const stock = await parts(t, ['--test-only-risky-parts']);
  assert.ok(stock.barcodes && stock.kept, `positive control: Chromium has them on (${JSON.stringify(stock)})`);
  // A computer without a graphics chip has no WebGPU to begin with.
  if (!stock.webgpu) t.diagnostic('NOT CHECKED: this computer has no WebGPU even with it switched on');
  // A caller's own list must not switch ours back on.
  const ours = await parts(t, ['--disable-features=LensOverlay', '--disable-blink-features=Serial']);
  assert.deepEqual(ours, { webgpu: false, barcodes: false, webgl: stock.webgl, kept: false });
});
