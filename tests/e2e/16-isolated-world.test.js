// Security design decision 3 (bite 6): agent JS runs in Morph's own isolated
// world, so a page that patches elementFromPoint, contains, getRootNode,
// outerHTML, readyState or focus can't fool an action.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { launchMorph, serveFixtures, connectBridge } from '../lib/harness.js';

async function setup(t) {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('hostile.html') });
  t.after(() => morph.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  return { site, mcp };
}
const ref = (s, re) => s.split('\n').find((l) => re.test(l)).match(/ref=(e\d+)/)[1];

test('a page faking readyState="loading" does not stall snapshots', async (t) => {
  const { mcp } = await setup(t);
  const t0 = Date.now();
  const { snapshot } = await mcp.tool('snapshot');
  assert.ok(Date.now() - t0 < 5000, `snapshot took ${Date.now() - t0} ms`);
  assert.match(snapshot, /button "Buy now"/);
});

test('a covered button is still refused when the page lies about hit-testing', async (t) => {
  const { mcp } = await setup(t);
  const { snapshot } = await mcp.tool('snapshot');
  const r = await mcp.client.callTool({ name: 'click', arguments: { ref: ref(snapshot, /button "Buy now"/) } });
  assert.equal(r.isError, true, `click should be refused: ${r.content[0].text}`);
  assert.equal((await mcp.tool('get_url')).title, 'Morph Fixture: Hostile', 'nothing was bought');
});

test('honest clicks and typing still work, and typing reaches the right field', async (t) => {
  const { mcp } = await setup(t);
  const { snapshot } = await mcp.tool('snapshot');
  await mcp.tool('click', { ref: ref(snapshot, /button "Honest button"/) });
  assert.equal((await mcp.tool('get_url')).title, 'honest click');
  await mcp.tool('type', { ref: ref(snapshot, /textbox "Name"/), text: 'Ada' });
  const after = (await mcp.tool('snapshot')).snapshot;
  assert.match(after, /textbox "Name" value="Ada"/);
  assert.doesNotMatch(after, /textbox "Decoy" value=/, 'typing went to the decoy');
});

test('after a navigation the world is recreated and fresh refs work', async (t) => {
  const { mcp } = await setup(t);
  const { snapshot } = await mcp.tool('snapshot');
  const nav = await mcp.tool('click', { ref: ref(snapshot, /link "Reload me"/) });
  assert.equal(nav.navigated, true);
  const fresh = (await mcp.tool('snapshot')).snapshot;
  await mcp.tool('click', { ref: ref(fresh, /button "Honest button"/) });
  assert.equal((await mcp.tool('get_url')).title, 'honest click');
});
