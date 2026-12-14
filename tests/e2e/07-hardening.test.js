// Red-team fixes: scheme allowlist, secret redaction, fail-closed hit-testing,
// safe typing, navigation detection under replaceState.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { launchMorph, serveFixtures, connectBridge } from '../lib/harness.js';

async function setup(t, page) {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url(page) });
  t.after(() => morph.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  return { site, mcp };
}
const ref = (s, re) => s.split('\n').find((l) => re.test(l)).match(/ref=(e\d+)/)[1];
const fails = async (mcp, name, args, re) => {
  const r = await mcp.client.callTool({ name, arguments: args });
  assert.equal(r.isError, true, `${name} ${JSON.stringify(args)} should fail`);
  assert.match(r.content[0].text, re);
};

test('navigate refuses file://, chrome:// and other non-web schemes', async (t) => {
  const { mcp } = await setup(t, 'hello.html');
  for (const url of ['file:///etc/hosts', 'chrome://settings', 'devtools://devtools/bundled/inspector.html', 'javascript:alert(1)', 'view-source:https://example.com']) {
    await fails(mcp, 'navigate', { url }, /only http, https and about:blank/);
  }
  const ok = await mcp.tool('navigate', { url: 'about:blank', observe: 'none' });
  assert.equal(ok.url, 'about:blank');
});

test('typed secrets never appear in snapshots or diffs', async (t) => {
  const { mcp } = await setup(t, 'secrets.html');
  const s = (await mcp.tool('snapshot')).snapshot;
  await mcp.tool('type', { ref: ref(s, /textbox "Username"/), text: 'ada' });
  for (const [re, secret] of [[/"Password"/, 'hunter2-pw'], [/"Card number"/, '4111111111111111'], [/"Verification code"/, '424242']]) {
    const r = await mcp.client.callTool({ name: 'type', arguments: { ref: ref(s, re), text: secret } });
    assert.ok(!r.isError, r.content[0].text);
    assert.doesNotMatch(JSON.stringify(r), new RegExp(secret), 'secret echoed in the diff');
  }
  const after = (await mcp.tool('snapshot')).snapshot;
  assert.match(after, /textbox "Username" value="ada"/, 'ordinary values still visible');
  assert.doesNotMatch(after, /hunter2-pw|4111111111111111|424242/);
  assert.match(after, /textbox "Card number" value="•••"/);
});

test('type refuses fields disabled by a fieldset', async (t) => {
  const { mcp } = await setup(t, 'secrets.html');
  const s = (await mcp.tool('snapshot')).snapshot;
  await fails(mcp, 'type', { ref: ref(s, /textbox "Locked field"/), text: 'x' }, /disabled or read-only/);
});

test('clicking a control whose center is a different nested control fails closed', async (t) => {
  const { mcp } = await setup(t, 'nested.html');
  const s = (await mcp.tool('snapshot')).snapshot;
  // Chromium hides children of role=button from the a11y tree, so the agent
  // can't even see the Delete button; the click must refuse, not delete.
  assert.doesNotMatch(s, /Delete/);
  await fails(mcp, 'click', { ref: ref(s, /button "Open card"/) }, /would land on a different control.*Delete/);
  const after = (await mcp.tool('get_url'));
  assert.equal(after.title, 'Morph Fixture: Nested', 'nothing was clicked');
});

test('a scroll-triggered replaceState does not hide the real navigation', async (t) => {
  const { mcp } = await setup(t, 'replacestate.html');
  const s = (await mcp.tool('snapshot')).snapshot;
  const r = await mcp.tool('click', { ref: ref(s, /link "Next chapter"/) });
  assert.equal(r.navigated, true);
  assert.equal(r.title, 'Morph Fixture: Second');
});
