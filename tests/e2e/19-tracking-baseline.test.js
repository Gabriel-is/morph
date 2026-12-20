// Tracking bite T0 (docs/design/tracking.md): what Morph's Chromium (CEF 158)
// already does about tracking, before any Morph protections. Each test pins
// today's behaviour, so a Chromium update that changes it fails loudly and
// the matrix gets updated instead of silently claiming credit. Tests that
// show stock Chromium IS trackable are the positive controls later bites
// have to flip.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { launchMorph, serveFixtures } from '../lib/harness.js';

const DAY = 24 * 3600;

async function setup(t, file) {
  const site = await serveFixtures();
  t.after(() => site.close());
  // Stock behaviour: Morph's own protections off.
  const morph = await launchMorph({ url: site.url(file), loopback: true, extraArgs: ['--cookie-cap-days=0'] });
  t.after(() => morph.close());
  const browser = await morph.connectPlaywright();
  t.after(() => browser.close());
  const page = await findPage(browser, site.url(file));
  return { site, morph, browser, page };
}

async function findPage(browser, url) {
  for (let i = 0; i < 50; i++) {
    const p = browser.contexts().flatMap((c) => c.pages()).find((p) => p.url() === url);
    if (p) return p;
    await new Promise((r) => setTimeout(r, 100));
  }
  throw new Error(`no page at ${url}`);
}

async function cookies(page) {
  const cdp = await page.context().newCDPSession(page);
  return (await cdp.send('Network.getAllCookies')).cookies;
}

test('A1 baseline: a 20-year cookie is capped at 400 days (header and script)', async (t) => {
  const { site, page } = await setup(t, 'tracking/id.html');
  await page.evaluate((u) => fetch(u), `${site.base}/__cookie?c=${encodeURIComponent(`hid=1; Max-Age=${20 * 365 * DAY}; Path=/`)}`);
  const now = Date.now() / 1000;
  const all = await cookies(page);
  for (const name of ['hid', 'tid']) {
    const c = all.find((c) => c.name === name);
    assert.ok(c, `${name} not stored`);
    const days = (c.expires - now) / DAY;
    assert.ok(days > 390 && days <= 400.1, `${name} lives ${days.toFixed(1)} days`);
  }
});

test('A3 positive control: stock Chromium lets a cleared cookie respawn from localStorage', async (t) => {
  const { page } = await setup(t, 'tracking/id.html');
  const first = await page.evaluate(() => window.result);
  assert.equal(first.respawned, false);
  const cdp = await page.context().newCDPSession(page);
  await cdp.send('Network.clearBrowserCookies');
  assert.equal((await cookies(page)).some((c) => c.name === 'tid'), false, 'cookie cleared');
  await page.reload();
  const again = await page.evaluate(() => window.result);
  assert.equal(again.respawned, true, 'respawned');
  assert.equal(again.id, first.id, 'same ID after "clearing cookies": the reel\'s situation');
});

test('A3 baseline: third-party storage is partitioned by top-level site', async (t) => {
  const { site, page } = await setup(t, 'hello.html');
  // localhost embedded in 127.0.0.1 writes an ID into its (partitioned) storage...
  const written = await page.evaluate((src) => new Promise((resolve) => {
    addEventListener('message', (e) => resolve(e.data), { once: true });
    const f = document.createElement('iframe');
    f.src = src;
    document.body.append(f);
  }), site.other('tracking/frame.html?write=1'));
  assert.ok(written.pid, 'the embedded frame stored an ID');
  // ...which localhost as a first party can't see.
  await page.goto(site.other('tracking/frame.html'));
  assert.equal((await page.evaluate(() => window.result)).id, null);
});

test('B8 baseline: WebRTC host candidates use mDNS names, not LAN IPs', async (t) => {
  const { page } = await setup(t, 'tracking/webrtc.html');
  const found = await page.evaluate(() => window.gather());
  assert.ok(found.length > 0, 'no ICE candidates gathered: the test would prove nothing');
  t.diagnostic(`candidates: ${found.map((c) => c.split(' ')[4]).join(', ')}`);
  const ips = found.map((c) => c.split(' ')[4]).filter((a) => a && !a.endsWith('.local'));
  assert.deepEqual(ips.filter((a) => !/^(127\.|::1$)/.test(a)), [], `leaked: ${ips.join(', ')}`);
});

test('B1 positive control: canvas readback is identical on every read and every site', async (t) => {
  const { site, page } = await setup(t, 'hello.html');
  const probe = () => {
    const c = document.createElement('canvas');
    c.width = 220; c.height = 40;
    const g = c.getContext('2d');
    g.textBaseline = 'top'; g.font = '16px Arial'; g.fillStyle = '#f60'; g.fillRect(0, 0, 100, 20);
    g.fillStyle = '#069'; g.fillText('Morph fingerprint ✓', 2, 15);
    return c.toDataURL();
  };
  const a = await page.evaluate(probe);
  const b = await page.evaluate(probe);
  await page.goto(site.other('hello.html'));
  const c = await page.evaluate(probe);
  assert.equal(a, b);
  assert.equal(a, c, 'same fingerprint on another site: linkable today');
});
