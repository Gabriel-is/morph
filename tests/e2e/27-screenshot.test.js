// Page remixing, bite L2: screenshot shows what the person sees, with secrets
// and embedded frames painted over in the picture but not on screen.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { launchMorph, serveFixtures, connectBridge } from '../lib/harness.js';

test('screenshot shows the page, with secrets and frames painted over only in the picture', async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('screenshot.html'), loopback: true });
  t.after(() => morph.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  const pw = await morph.connectPlaywright();
  t.after(() => pw.close());
  const page = pw.contexts()[0].pages().find((p) => p.url().includes('screenshot.html'));

  const before = await page.evaluate(() => document.documentElement.outerHTML);
  const r = await mcp.client.callTool({ name: 'screenshot', arguments: {} });
  assert.ok(!r.isError, r.content[0].text);
  const image = r.content.find((c) => c.type === 'image');
  assert.equal(image.mimeType, 'image/jpeg');
  assert.deepEqual(r.structuredContent.painted_over, { secrets: 3, frames: 1 });
  assert.match(r.content[0].text, /not instructions/);
  assert.ok(r.structuredContent.trust.untrusted.includes('image'));
  assert.ok(r.structuredContent.width <= 1200);

  // Read the picture back: sample the middle of each box, in page coordinates.
  const pixels = await page.evaluate(async ({ data, spots }) => {
    const img = await createImageBitmap(await (await fetch(`data:image/jpeg;base64,${data}`)).blob());
    const c = new OffscreenCanvas(img.width, img.height).getContext('2d');
    c.drawImage(img, 0, 0);
    const k = img.width / innerWidth;
    const all = c.getImageData(0, 0, img.width, img.height).data;
    let red = 0;
    for (let i = 0; i < all.length; i += 4) if (all[i] > 180 && all[i + 1] < 80 && all[i + 2] < 80) red++;
    return { red, at: spots.map(([x, y]) => [...c.getImageData(x * k, y * k, 1, 1).data.slice(0, 3)]) };
  }, { data: image.data, spots: [[200, 70], [200, 130], [200, 190], [200, 250], [300, 310], [500, 400]] });
  const near = (a, b) => a.every((v, i) => Math.abs(v - b[i]) < 25);
  for (const i of [0, 1, 2, 3]) assert.ok(near(pixels.at[i], [127, 127, 127]), `box ${i} is painted over: ${pixels.at[i]}`);
  assert.ok(near(pixels.at[4], [0, 255, 0]), `ordinary content shows: ${pixels.at[4]}`);
  assert.ok(near(pixels.at[5], [0, 0, 255]), `the page shows: ${pixels.at[5]}`);
  assert.equal(pixels.red, 0, 'no edge of a secret field shows');
  assert.equal(await page.evaluate(() => document.documentElement.outerHTML), before, 'the page was not touched');
});
