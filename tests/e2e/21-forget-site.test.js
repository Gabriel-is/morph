// Tracking bite T2 (A3): forget_site erases a site's cookies AND every copy
// in site storage, so an ID can't respawn. Test 19 is the positive control:
// clearing only cookies lets the same ID come back.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { launchMorph, serveFixtures, connectBridge } from '../lib/harness.js';

test('forget_site: the ID does not respawn, and other sites are untouched', async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('tracking/id.html'), loopback: true });
  t.after(() => morph.close());
  const browser = await morph.connectPlaywright();
  t.after(() => browser.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  let page;
  for (let i = 0; i < 50 && !page; i++) {
    page = browser.contexts().flatMap((c) => c.pages()).find((p) => p.url() === site.url('tracking/id.html'));
    if (!page) await new Promise((r) => setTimeout(r, 100));
  }
  // The other site gets an ID too; it must survive.
  await page.goto(site.other('tracking/id.html'));
  const otherId = (await page.evaluate(() => window.result)).id;
  await page.goto(site.url('tracking/id.html'));
  const first = (await page.evaluate(() => window.result)).id;

  const r = await mcp.tool('forget_site', { site: site.base });
  assert.ok(r.cookies >= 1, `erased ${r.cookies} cookies`);
  assert.equal(r.host, '127.0.0.1');

  await page.reload();
  const again = await page.evaluate(() => window.result);
  assert.equal(again.respawned, false, 'respawned from storage');
  assert.notEqual(again.id, first, 'a fresh ID, not the old one');

  await page.goto(site.other('tracking/id.html'));
  assert.equal((await page.evaluate(() => window.result)).id, otherId, 'other site kept its data');
});

test('forget_site rejects a non-site', async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('hello.html') });
  t.after(() => morph.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  const r = await mcp.client.callTool({ name: 'forget_site', arguments: { site: 'https://' } });
  assert.equal(r.isError, true);
});
