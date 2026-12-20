// Tracking bite T1 (A1): cookies on sites you haven't kept live at most
// --cookie-cap-days (default 7). Test 19 is the positive control: with the
// cap off, the same cookies live 400 days.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { launchMorph, serveFixtures } from '../lib/harness.js';

const DAY = 24 * 3600;
const TWENTY_YEARS = 20 * 365 * DAY;

async function setup(t, extraArgs = []) {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('tracking/id.html'), loopback: true, extraArgs });
  t.after(() => morph.close());
  const browser = await morph.connectPlaywright();
  t.after(() => browser.close());
  let page;
  for (let i = 0; i < 50 && !page; i++) {
    page = browser.contexts().flatMap((c) => c.pages()).find((p) => p.url() === site.url('tracking/id.html'));
    if (!page) await new Promise((r) => setTimeout(r, 100));
  }
  const cdp = await page.context().newCDPSession(page);
  await page.evaluate((u) => fetch(u), `${site.base}/__cookie?c=${encodeURIComponent(`hid=h1; Max-Age=${TWENTY_YEARS}; Path=/; HttpOnly`)}`);
  return { morph, cdp };
}

/** Days left on each named cookie, once the sweep has had a chance to run. */
async function lifetimes(cdp, names, settle = 5000) {
  await new Promise((r) => setTimeout(r, settle));
  const { cookies } = await cdp.send('Network.getAllCookies');
  const now = Date.now() / 1000;
  return Object.fromEntries(names.map((n) => {
    const c = cookies.find((c) => c.name === n);
    assert.ok(c, `${n} missing`);
    return [n, { days: (c.expires - now) / DAY, c }];
  }));
}

test('20-year cookies, by header and by script, are capped at 7 days by default', async (t) => {
  const { morph, cdp } = await setup(t);
  const l = await lifetimes(cdp, ['hid', 'tid']);
  for (const [n, { days }] of Object.entries(l)) assert.ok(days > 6.9 && days <= 7.01, `${n}: ${days.toFixed(2)} days`);
  assert.match(morph.log(), /cookies capped at 7 days/);
});

test('capping keeps the cookie otherwise unchanged (value, host-only, HttpOnly, path)', async (t) => {
  const { cdp } = await setup(t);
  const { hid, tid } = await lifetimes(cdp, ['hid', 'tid']);
  assert.equal(hid.c.value, 'h1');
  assert.equal(hid.c.httpOnly, true);
  assert.equal(hid.c.domain, '127.0.0.1', 'still host-only, not .127.0.0.1');
  assert.equal(hid.c.path, '/');
  assert.match(tid.c.value, /^[0-9a-f-]{36}$/);
  const { cookies } = await cdp.send('Network.getAllCookies');
  assert.equal(cookies.filter((c) => c.name === 'hid').length, 1, 'no duplicate left behind');
});

test('--cookie-cap-days=1 caps at a day', async (t) => {
  const { cdp } = await setup(t, ['--cookie-cap-days=1']);
  const { hid } = await lifetimes(cdp, ['hid']);
  assert.ok(hid.days > 0.9 && hid.days <= 1.01, `${hid.days}`);
});

test('a kept site keeps its cookie lifetimes', async (t) => {
  const { cdp } = await setup(t, ['--keep-sites=127.0.0.1']);
  const { hid } = await lifetimes(cdp, ['hid']);
  assert.ok(hid.days > 390, `${hid.days}`);
});
