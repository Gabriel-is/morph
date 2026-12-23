// Tracking bite H1, part 1 (docs/design/tracking.md): the best-known trackers
// are blocked with no flags, whatever a site's consent banner says. The
// fixture is the site from the "Reject all" study: it loads every vendor
// before you choose and again after you click "Reject all".
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, writeFileSync, readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { launchMorph, serveFixtures, connectBridge, FIXTURES } from '../lib/harness.js';

// The vendor list lives in the fixture; read it from there so they can't drift.
const page = readFileSync(join(FIXTURES, 'tracking/reject-all.html'), 'utf8');
const VENDORS = [...page.match(/VENDORS = \[([^\]]+)\]/)[1].matchAll(/'([^']+)'/g)].map((m) => m[1]);
const WORKER = 'www.google-analytics.com/g/collect'; // from tracking/worker.js
const WORKERS = ['dedicated', 'service', 'shared'];
// Known gap: Chromium doesn't apply rules to WebSockets that belong to no
// page. If this list starts failing, the gap may have closed: update the matrix.
const SOCKET_GAP = ['service', 'shared'];
const EXTRA = ['www.facebook.com/tr', 'www.googletagmanager.com/ns.html']; // by redirect, by frame
const LISTED = ['cdn.mxpnl.com/libs/mixpanel-2-latest.min.js', 'mc.yandex.ru/metrika/tag.js', 'static.hotjar.com/c/hotjar-1.js'];
const SITE = 'news.morph.test';
// Every host goes to the fixture server, port included, so the page can use
// the trackers' real URLs and no request leaves the machine.
const net = (port) => [`--host-resolver-rules=MAP * 127.0.0.1:${port}`, '--ignore-certificate-errors'];
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

/** Load the page, click "Reject all", and return the requests that arrived.
 * `expect`: how many tracker requests to wait for (the control's; else 0). */
async function run(t, extraArgs = [], expect = 0) {
  const site = await serveFixtures({ tls: true });
  t.after(() => site.close());
  const morph = await launchMorph({ url: `https://${SITE}/tracking/reject-all.html`, extraArgs: [...net(site.port), ...extraArgs] });
  t.after(() => morph.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  const arrived = (v, phase) => site.requests.filter((r) => r.host + r.path === v && r.query.includes(`phase=${phase}`));
  const until = async (ok) => { for (let i = 0; i < 100 && !ok(); i++) await wait(50); };
  await until(() => arrived(`${SITE}/content/main.js`, 'before').length);
  const { snapshot } = await mcp.tool('snapshot');
  await mcp.tool('click', { ref: snapshot.match(/button "Reject all".*?ref=(e\d+)/)[1] });
  await until(() => arrived(`${SITE}/content/main.js`, 'after').length);
  await until(() => arrived(`${SITE}/content/main.js`, 'worker').length === WORKERS.length); // every worker ran
  const trackers = () => site.requests.filter((r) => r.query.includes('phase=') && [...VENDORS, ...EXTRA, WORKER].includes(r.host + r.path));
  if (expect) await until(() => trackers().length >= expect);
  else await wait(1000); // time for a leak to show up
  const sockets = (host) => site.requests.filter((r) => r.ws && r.host === host).map((r) => r.query.match(/via=(\w+)/)[1]).sort();
  await until(() => sockets(SITE).length === WORKERS.length + 1); // the site's own live connections
  const listed = () => LISTED.filter((v) => arrived(v, 'lists').length);
  return { morph, site, arrived, trackers, listed, sockets };
}

function assertBlocked({ arrived, trackers, sockets }) {
  // The page tags its requests with phase=; Chromium's own calls to Google
  // (a separate gap, see tracking.md) have none.
  assert.deepEqual(trackers().map((r) => r.host + r.path + r.query), [], 'trackers reached the server');
  assert.equal(arrived(`${SITE}/content/main.js`, 'worker').length, WORKERS.length, 'the workers ran');
  assert.deepEqual(sockets('www.google-analytics.com'), SOCKET_GAP, "no WebSocket to a tracker from the page or the page's worker");
  assert.deepEqual(sockets(SITE), ['page', ...WORKERS].sort(), "the site's own WebSockets work");
  for (const phase of ['before', 'after']) {
    assert.ok(arrived(`${SITE}/content/main.js`, phase).length, `the site's own script loads (${phase})`);
    assert.ok(arrived('connect.facebook.net/en_US/sdk.js', phase).length, `Facebook login loads (${phase})`);
  }
}

test('with no flags, no known tracker loads, before or after "Reject all"', async (t) => {
  const r = await run(t);
  assertBlocked(r);
  assert.match(r.morph.log(), /morph: built-in tracker blocking on, \d+ rules/);
  assert.deepEqual(r.listed(), [], 'trackers known only to EasyList/EasyPrivacy are blocked too');
  assert.deepEqual(r.sockets('ws.hotjar.com'), [], 'WebSockets to them too');
});

test('positive control: with blocking off, every tracker loads, before and after', async (t) => {
  const { arrived, morph, sockets } = await run(t, ['--test-only-no-tracker-blocking'], VENDORS.length * 6 + WORKERS.length + EXTRA.length);
  for (const phase of ['before', 'after']) {
    for (const v of VENDORS) {
      const via = arrived(v, phase).map((r) => r.query.match(/via=(\w+)/)?.[1] ?? 'script').sort();
      assert.deepEqual(via, ['beacon', 'img', 'script'], `${v} (${phase})`);
    }
  }
  assert.deepEqual(arrived(WORKER, 'worker').map((r) => r.query.match(/via=(\w+)/)[1]).sort(), WORKERS);
  for (const v of EXTRA) assert.equal(arrived(v, 'extra').length, 1, v);
  assert.deepEqual(sockets('www.google-analytics.com'), ['page', ...WORKERS].sort());
  assert.deepEqual(sockets('ws.hotjar.com'), ['page']);
  assert.match(morph.log(), /WARNING: tracker blocking is OFF/);
});

test('a filter list cannot switch the built-in list off with exceptions', async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'morph-test-'));
  const hosts = new Set(VENDORS.map((v) => v.split('/')[0]));
  writeFileSync(join(dir, 'allow.txt'), [...hosts].map((h) => `@@||${h}^`).join('\n') + '\n');
  const r = await run(t, [`--adblock-lists=${dir}`]);
  assert.deepEqual(r.listed(), LISTED, '--adblock-lists replaces the bundled lists');
  assert.match(r.morph.log(), /morph: adblock: 1 list, \d+ rules/);
  assertBlocked(r);
});
