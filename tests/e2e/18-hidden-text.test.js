// Security design decision 4 (bite 8): text a sighted user can't see is
// counted and left out by default, and shown apart with hidden=true.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { launchMorph, serveFixtures, connectBridge } from '../lib/harness.js';

async function setup(t) {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('hidden.html') });
  t.after(() => morph.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  return mcp;
}
const KINDS = ['OFFSCREEN', 'OPACITY', 'FONTSIZE', 'WHITE', 'ZEROSIZE', 'CLIPPATH', 'SRONLY'];

test('hidden text is left out by default, and counted', async (t) => {
  const mcp = await setup(t);
  const { snapshot } = await mcp.tool('snapshot');
  for (const k of KINDS) assert.doesNotMatch(snapshot, new RegExp(`HIDDEN-${k}`), `${k} leaked:\n${snapshot}`);
  assert.match(snapshot, /^hidden: 7 text runs omitted \(snapshot hidden=true\)$/m);
});

test('visible text stays, including light text on a dark card', async (t) => {
  const mcp = await setup(t);
  const { snapshot } = await mcp.tool('snapshot');
  assert.match(snapshot, /Visible description of the product/);
  assert.match(snapshot, /Dark card text stays visible/);
  assert.match(snapshot, /White hero text on a gradient/);
  assert.match(snapshot, /Visible after sr-only/);
});

test('an sr-only label still names its control', async (t) => {
  const mcp = await setup(t);
  const { snapshot } = await mcp.tool('snapshot');
  assert.match(snapshot, /textbox "Search the catalogue" ref=e\d+/);
});

test('hidden=true shows each hidden run under hidden-text, inside the fence', async (t) => {
  const mcp = await setup(t);
  const r = await mcp.client.callTool({ name: 'snapshot', arguments: { hidden: true } });
  const text = r.content[0].text;
  const section = text.slice(text.indexOf('hidden-text (not visible on the page)'));
  assert.ok(text.indexOf('hidden-text') > text.indexOf('<<<page nonce='), 'inside the fence');
  assert.ok(section.indexOf('<<<end nonce=') > 0, 'before the end of the fence');
  for (const k of KINDS) assert.match(section, new RegExp(`text "HIDDEN-${k}`), k);
});
