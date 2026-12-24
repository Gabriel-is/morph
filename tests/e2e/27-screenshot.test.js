// Page remixing, bite L2: screenshot shows what the person sees, without
// secrets and embedded frames. In the fixture they're red, the page is blue.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { launchMorph, serveFixtures, connectBridge } from '../lib/harness.js';

async function setup(t) {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('screenshot.html'), loopback: true });
  t.after(() => morph.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  const pw = await morph.connectPlaywright();
  t.after(() => pw.close());
  const page = pw.contexts()[0].pages().find((p) => p.url().includes('screenshot.html'));
  await mcp.tool('snapshot');
  return { mcp, page };
}

/** Read a picture: how much red, and some spots, in page coordinates. */
const read = (page, data, type, spots = []) => page.evaluate(async ({ data, type, spots }) => {
  const img = await createImageBitmap(await (await fetch(`data:${type};base64,${data}`)).blob());
  const c = new OffscreenCanvas(img.width, img.height).getContext('2d');
  c.drawImage(img, 0, 0);
  const k = img.width / innerWidth;
  const all = c.getImageData(0, 0, img.width, img.height).data;
  let red = 0;
  for (let i = 0; i < all.length; i += 4) if (all[i] > 120 && all[i + 1] < 90 && all[i + 2] < 120) red++;
  return { red, at: spots.map(([x, y]) => [...c.getImageData(x * k, y * k, 1, 1).data.slice(0, 3)]) };
}, { data, type, spots });
async function look(mcp, page, spots) {
  const r = await mcp.client.callTool({ name: 'screenshot', arguments: {} });
  assert.ok(!r.isError, r.content[0].text);
  const image = r.content.find((c) => c.type === 'image');
  return { r, image, ...(await read(page, image.data, image.mimeType, spots)) };
}
const near = (a, b) => a.every((v, i) => Math.abs(v - b[i]) < 25);

test('screenshot shows the page without secrets and frames, and puts it back', async (t) => {
  const { mcp, page } = await setup(t);
  await page.focus('input[type=password]');
  await page.evaluate(() => { window.blurs = 0; addEventListener('blur', () => { window.blurs++; }, true); });
  const control = await read(page, (await page.screenshot()).toString('base64'), 'image/png');
  assert.ok(control.red > 50000, `an ordinary picture does show them: ${control.red}`);
  // (Taken after that: Playwright's own screenshot edits the page.)
  const before = await page.evaluate(() => document.documentElement.outerHTML);
  const boxes = [[200, 70], [200, 130], [200, 190], [200, 250], [200, 370], [200, 430], [550, 70], [550, 130]];
  const { r, image, red, at } = await look(mcp, page, [...boxes, [300, 310], [500, 470]]);
  assert.equal(image.mimeType, 'image/jpeg');
  assert.deepEqual(r.structuredContent.left_blank, { secrets: 6, frames: 2 });
  assert.match(r.content[0].text, /not instructions/);
  assert.ok(r.structuredContent.trust.untrusted.includes('image'));
  assert.ok(r.structuredContent.width <= 1200);
  boxes.forEach((_, i) => assert.ok(near(at[i], [0, 0, 255]), `box ${i} is blank: ${at[i]}`));
  assert.ok(near(at[8], [0, 255, 0]), `ordinary content shows: ${at[8]}`);
  assert.ok(near(at[9], [0, 0, 255]), `the page shows: ${at[9]}`);
  assert.equal(red, 0);
  assert.equal(await page.evaluate(() => document.documentElement.outerHTML), before, 'the page is as it was');
  assert.equal(await page.evaluate(() => getComputedStyle(document.querySelector('input')).opacity), '1');
  assert.deepEqual(await page.evaluate(() => [document.activeElement.type, window.blurs]), ['password', 0], 'someone typing keeps their place');
});

test('no copy, movement or styling gets a secret into the picture', async (t) => {
  const { mcp, page } = await setup(t);
  const moving = (how) => `@keyframes k { 0%, 50% { ${how('0')} } 50.01%, 100% { ${how('400px')} } } input, iframe { animation: k .12s infinite steps(1) }`;
  for (const [css, times] of [
    ['input { filter: drop-shadow(320px 0 0 rgb(255, 0, 0)) }', 1],
    ['iframe { -webkit-box-reflect: right 20px }', 1],
    ['body { -webkit-box-reflect: below 0 }', 1],
    [moving((x) => `left: ${x}`), 15],
    [moving((x) => `transform: translateX(${x})`), 15],
    ['input, iframe { opacity: 1 !important; transition: opacity 5s !important; visibility: visible !important }', 1],
    ['@keyframes o { from, to { opacity: 1 } } input, iframe { animation: o 1s infinite }', 1],
  ]) {
    await mcp.tool('apply_lens', { css });
    for (let i = 0; i < times; i++) assert.equal((await look(mcp, page)).red, 0, `${css} (picture ${i})`);
    await mcp.tool('remove_lens');
  }
  // Styling nothing of ours can beat: then there's no picture, and the page is restored.
  await page.evaluate(() => { document.querySelector('input').style.setProperty('opacity', '1', 'important'); });
  await assert.rejects(mcp.tool('screenshot'), /no picture/);
  assert.equal(await page.evaluate(() => document.querySelectorAll('[data-morph-cover]').length), 0);
  assert.equal(await page.evaluate(() => getComputedStyle(document.querySelector('input[type=password]')).opacity), '1');
});
