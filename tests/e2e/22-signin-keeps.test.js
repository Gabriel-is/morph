// Tracking bite T1b (decision 2): signing in with "keep me signed in" keeps
// the site's cookies past the 7-day cap; other sign-ins and script submits
// don't. Test 20 is the control (a site you haven't kept is capped).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { launchMorph, serveFixtures, connectBridge } from '../lib/harness.js';

const DAY = 24 * 3600;
const KEPT = /keeping 127\.0\.0\.1's cookies \(you signed in with "keep me signed in"\)/;
const ref = (s, re) => s.split('\n').find((l) => re.test(l)).match(/ref=(e\d+)/)[1];
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

async function start(t, site, opts = {}) {
  const morph = await launchMorph({ url: site.url('tracking/login.html'), loopback: true, ...opts });
  t.after(() => morph.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  const browser = await morph.connectPlaywright();
  t.after(() => browser.close());
  const page = browser.contexts().flatMap((c) => c.pages()).find((p) => p.url().includes('tracking/login.html'));
  return { morph, mcp, page };
}

async function sidDays(page) {
  const cdp = await page.context().newCDPSession(page);
  const { cookies } = await cdp.send('Network.getAllCookies');
  const sid = cookies.find((c) => c.name === 'sid');
  assert.ok(sid, 'sid missing');
  return (sid.expires - Date.now() / 1000) / DAY;
}

async function signIn(mcp, tick) {
  const s = (await mcp.tool('snapshot')).snapshot;
  if (tick) await mcp.tool('click', { ref: ref(s, /checkbox "Keep me signed in"/) });
  await mcp.tool('click', { ref: ref(s, /button "Sign in"/) });
  await wait(500);
}

test('"keep me signed in" keeps the site: long cookies survive the cap and a restart', async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const profileDir = mkdtempSync(join(tmpdir(), 'morph-test-'));
  const first = await start(t, site, { profileDir, extraArgs: ['--keep-sites=example.com'] });
  await signIn(first.mcp, true);
  assert.match(first.morph.log(), KEPT);
  // Only the learned site is saved, never --keep-sites entries.
  assert.deepEqual(JSON.parse(readFileSync(join(profileDir, 'morph-kept-sites.json'), 'utf8')), ['127.0.0.1']);
  await wait(4500); // two cap sweeps
  assert.ok((await sidDays(first.page)) > 390, 'kept site lost its long cookie');
  await first.morph.close();

  const again = await start(t, site, { profileDir });
  assert.match(again.morph.log(), /cookies capped at 7 days for sites you haven't kept, kept: 127\.0\.0\.1/);
});

test('signing in without ticking the box does not keep the site', async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const { morph, mcp, page } = await start(t, site);
  await signIn(mcp, false);
  await wait(4500);
  assert.doesNotMatch(morph.log(), /keeping .* cookies/);
  assert.ok((await sidDays(page)) <= 7.01, 'not kept, so capped');
});

test('a page that submits its own sign-in, with the box ticked, is not kept', async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('tracking/login.html?autosubmit=1') });
  t.after(() => morph.close());
  for (let i = 0; i < 50 && !site.posts.length; i++) await wait(100);
  assert.ok(site.posts.some((p) => p.body.get('remember_me') === 'on'), 'the script submit was sent');
  await wait(500);
  assert.doesNotMatch(morph.log(), /keeping .* cookies/);
});

test('a page cannot get another site kept by posting a fake sign-in to it', async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('tracking/crosspost.html') });
  t.after(() => morph.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  const s = (await mcp.tool('snapshot')).snapshot;
  await mcp.tool('click', { ref: ref(s, /button "Continue"/) });
  await wait(500);
  assert.ok(site.requests.some((r) => r.host === 'localhost' && r.path === '/tracking/login.html'), 'the cross-site POST was sent');
  assert.doesNotMatch(morph.log(), /keeping .* cookies/);
});
