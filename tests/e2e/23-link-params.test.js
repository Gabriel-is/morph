// Tracking bite T3 (A5): per-click tracking IDs are removed from page and
// frame navigations before they leave the browser. The fixture server
// records the query each request actually arrives with.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { launchMorph, serveFixtures, connectBridge } from '../lib/harness.js';

const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const ref = (s, re) => s.split('\n').find((l) => re.test(l)).match(/ref=(e\d+)/)[1];
const seen = (site, path) => site.requests.filter((r) => r.path === path).map((r) => r.query);

async function setup(t, url) {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: url(site) });
  t.after(() => morph.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  return { site, mcp };
}

test('a decorated start URL loads without its tracking parameters', async (t) => {
  const { site, mcp } = await setup(t, (s) => s.url('hello.html?utm_source=news&fbclid=ABC&id=7'));
  for (let i = 0; i < 60 && !seen(site, '/hello.html').length; i++) await wait(50);
  assert.deepEqual(seen(site, '/hello.html'), ['?id=7']);
  assert.equal((await mcp.tool('get_url')).url, site.url('hello.html?id=7'));
});

test('clicking a decorated link, and a decorated iframe, arrive clean', async (t) => {
  const { site, mcp } = await setup(t, (s) => s.url('tracking/links.html'));
  for (let i = 0; i < 60 && !seen(site, '/hello.html').length; i++) await wait(50);
  assert.deepEqual(seen(site, '/hello.html'), ['?v=2'], 'iframe');
  const s = (await mcp.tool('snapshot')).snapshot;
  await mcp.tool('click', { ref: ref(s, /link "Go to second"/) });
  assert.deepEqual(seen(site, '/second.html'), ['?keep=1']);
  assert.equal((await mcp.tool('get_url')).url, site.url('second.html?keep=1#part'));
});

test('control: a fetch keeps its parameters, so the server would see them', async (t) => {
  // Only navigations are cleaned; subresource requests are left alone.
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('hello.html'), loopback: true });
  t.after(() => morph.close());
  const browser = await morph.connectPlaywright();
  t.after(() => browser.close());
  const page = browser.contexts().flatMap((c) => c.pages()).find((p) => p.url() === site.url('hello.html'));
  await page.evaluate(() => fetch('/second.html?fbclid=XHR'));
  assert.deepEqual(seen(site, '/second.html'), ['?fbclid=XHR']);
});

test('a redirect to a decorated landing page arrives clean (the usual ad-click path)', async (t) => {
  const { site, mcp } = await setup(t, (s) => s.url(`__redirect?to=${encodeURIComponent('/hello.html?gclid=REDIR&id=9')}`));
  for (let i = 0; i < 60 && !seen(site, '/hello.html').length; i++) await wait(50);
  assert.deepEqual(seen(site, '/hello.html'), ['?id=9']);
  assert.equal((await mcp.tool('get_url')).url, site.url('hello.html?id=9'));
});
