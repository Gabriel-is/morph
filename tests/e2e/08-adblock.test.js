// Ad/tracker blocking, ported from Grab (docs/design/adblock.md), bite 1:
// network blocking in the shell. "Blocked" means the request never reached
// the fixture server.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { join } from 'node:path';
import { launchMorph, serveFixtures, connectBridge, FIXTURES } from '../lib/harness.js';

const LISTS = join(FIXTURES, 'filters');
// Replaces the bundled lists with one that blocks nothing here.
const NONE = join(FIXTURES, 'filters-none');
// Fake hosts resolve to the local fixture server: no real DNS, fully offline.
const hosts = ['--host-resolver-rules=MAP www.morph.test 127.0.0.1, MAP tracker.example.test 127.0.0.1'];

async function load(t, { adblock, page = 'adblock.html' }) {
  const site = await serveFixtures();
  t.after(() => site.close());
  const url = `http://www.morph.test:${site.port}/${page}`;
  const morph = await launchMorph({ url, extraArgs: [...hosts, `--adblock-lists=${adblock ? LISTS : NONE}`] });
  t.after(() => morph.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  // Wait until the page (and, on the fixture page, its last allowed script) has loaded.
  // Poll for every request we expect to arrive (no fixed sleeps), then give
  // blocked ones a short grace period in which they'd have shown up if not blocked.
  const expected = page === 'adblock.html'
    ? (adblock ? ['/content/main.js', '/ads/allowed.js', '/pixel/track.gif'] : ['/content/main.js', '/ads/banner.js', '/ads/frame.html', '/pixel/track.gif'])
    : [`/${page}`];
  const arrived = () => expected.every((p) => site.requests.some((r) => r.path === p));
  for (let i = 0; i < 60 && !arrived(); i++) await new Promise((r) => setTimeout(r, 50));
  await new Promise((r) => setTimeout(r, 300));
  const seen = (host, path, query = '') => site.requests.some((r) => r.host === host && r.path === path && r.query.startsWith(query));
  return { site, morph, mcp, seen };
}

test('blocks ads and third-party trackers, honours exceptions and first-party use', async (t) => {
  const { seen, morph } = await load(t, { adblock: true });
  assert.ok(seen('www.morph.test', '/adblock.html'), 'page itself loads');
  assert.ok(!seen('www.morph.test', '/ads/banner.js'), '/ads/* script must be blocked');
  assert.ok(!seen('www.morph.test', '/ads/frame.html'), 'ad iframe must be blocked');
  assert.ok(!seen('tracker.example.test', '/pixel/track.gif'), 'third-party tracker must be blocked');
  assert.ok(seen('www.morph.test', '/ads/allowed.js'), '@@ exception must let allowed.js through');
  assert.ok(seen('www.morph.test', '/content/main.js'), 'ordinary content loads');
  assert.ok(seen('www.morph.test', '/pixel/track.gif', '?fp=1'), 'same path first-party is not blocked ($third-party)');
  assert.match(morph.log(), /morph: adblock: 1 list, \d+ rules/);
});

test('control: with lists that do not cover them, the same ads load', async (t) => {
  const { seen } = await load(t, { adblock: false });
  for (const [h, p] of [['www.morph.test', '/ads/banner.js'], ['www.morph.test', '/ads/frame.html'], ['tracker.example.test', '/pixel/track.gif']]) {
    assert.ok(seen(h, p), `${h}${p} should load when blocking is off`);
  }
});

test('never blocks the top-level document, even if its URL matches a rule', async (t) => {
  const { mcp, seen } = await load(t, { adblock: true, page: 'ads/page.html' });
  assert.ok(seen('www.morph.test', '/ads/page.html'));
  assert.equal((await mcp.tool('get_url')).title, 'Morph Fixture: Ads Page');
});

test('reports blocking stats on shutdown', async (t) => {
  const { morph } = await load(t, { adblock: true });
  await morph.close();
  const m = morph.log().match(/morph: adblock blocked (\d+) of (\d+) requests/);
  assert.ok(m, morph.log());
  assert.ok(Number(m[1]) >= 3, `blocked ${m[1]}`);
});

test('a missing lists folder logs a warning and keeps the bundled and built-in lists', async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('hello.html'), extraArgs: ['--adblock-lists=/nonexistent/morph-lists'] });
  t.after(() => morph.close());
  assert.match(morph.log(), /morph: adblock: can't use --adblock-lists: /);
  assert.match(morph.log(), /morph: built-in tracker blocking on, \d+ rules/);
  assert.match(morph.log(), /morph: adblock: bundled lists \(EasyList \d+, EasyPrivacy \d+\)/);
});

test('a tracking-decorated ad iframe stays blocked (link stripping runs first)', async (t) => {
  const { seen } = await load(t, { adblock: true, page: 'adblock-decorated.html' });
  assert.ok(seen('www.morph.test', '/adblock-decorated.html'), 'page loads');
  assert.ok(!seen('www.morph.test', '/ads/frame.html'), 'decorated ad iframe must still be blocked');
});

test('control: without blocking, the same iframe loads, stripped of its gclid', async (t) => {
  const { site } = await load(t, { adblock: false, page: 'adblock-decorated.html' });
  for (let i = 0; i < 60 && !site.requests.some((r) => r.path === '/ads/frame.html'); i++) await new Promise((r) => setTimeout(r, 50));
  assert.deepEqual(site.requests.filter((r) => r.path === '/ads/frame.html').map((r) => r.query), ['']);
});
