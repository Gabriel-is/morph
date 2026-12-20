// Task 5: actions return only what changed, plus a one-line digest.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { launchMorph, serveFixtures, connectBridge } from '../lib/harness.js';
import { tokens } from '../lib/metrics.js';

async function setup(t, page) {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url(page) });
  t.after(() => morph.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  return { site, morph, mcp };
}
const ref = (snapshot, re) => snapshot.split('\n').find((l) => re.test(l)).match(/ref=(e\d+)/)[1];
const call = async (mcp, name, args) => {
  const r = await mcp.client.callTool({ name, arguments: args });
  assert.ok(!r.isError, r.content[0].text);
  return { ...r.structuredContent, text: r.content[0].text };
};

test('typing returns only the changed control, far smaller than a full snapshot', async (t) => {
  const { mcp } = await setup(t, 'form.html');
  const full = (await mcp.tool('snapshot')).snapshot;
  const r = await call(mcp, 'type', { ref: ref(full, /textbox "Email"/), text: 'ada@example.test' });
  assert.equal(r.new_page, false);
  assert.deepEqual(r.changes, { added: 0, removed: 0, changed: 1 });
  assert.equal(r.snapshot, '  form\n~   textbox "Email" value="ada@example.test" required ref=e2\n');
  assert.match(r.digest, /^typed into e2 · 1 changed$/);
  // The untrusted-content fence (bite 7) is a fixed ~40 tokens per reply,
  // so compare what varies: the digest and the lines.
  const varying = `${r.digest}\n${r.snapshot}`;
  assert.ok(tokens(varying) * 4 < tokens(full), `diff ${tokens(varying)} vs full ${tokens(full)}`);
});

test('added, removed and title changes are reported against the last snapshot', async (t) => {
  const { mcp } = await setup(t, 'dynamic.html');
  const s = (await mcp.tool('snapshot')).snapshot;
  const add = await call(mcp, 'click', { ref: ref(s, /button "Add item"/) });
  assert.match(add.snapshot, /^\+ +listitem "Eggs"$/m);
  assert.equal(add.changes.added, 1);

  const rm = await call(mcp, 'click', { ref: ref(s, /button "Remove last"/) });
  assert.match(rm.snapshot, /^- +listitem "Eggs"$/m);
  assert.equal(rm.changes.removed, 1);

  const rename = await call(mcp, 'click', { ref: ref(s, /button "Rename"/) });
  assert.match(rename.digest, /title changed · no changes/);
  assert.equal(rename.title, 'Todo (edited)');
  assert.equal(rename.snapshot, '');
});

test('snapshot diff=true picks up async changes after an action', async (t) => {
  const { mcp } = await setup(t, 'dynamic.html');
  const s = (await mcp.tool('snapshot')).snapshot;
  const later = await call(mcp, 'click', { ref: ref(s, /button "Add later"/) });
  assert.doesNotMatch(later.snapshot, /Coffee/);
  await new Promise((r) => setTimeout(r, 1300));
  const poll = await call(mcp, 'snapshot', { diff: true });
  assert.match(poll.snapshot, /^\+ +listitem "Coffee"$/m);
  const again = await call(mcp, 'snapshot', { diff: true });
  assert.equal(again.digest, 'snapshot · no changes');
});

test('blocked submit surfaces the validation message; a navigation returns the new page in full', async (t) => {
  const { mcp } = await setup(t, 'form.html');
  const s = (await mcp.tool('snapshot')).snapshot;
  const blocked = await call(mcp, 'click', { ref: ref(s, /button "Create account"/) });
  assert.equal(blocked.navigated, false);
  assert.match(blocked.snapshot, /^\+ alert "/m);

  const link = await call(mcp, 'navigate', { url: blocked.url.replace('form.html', 'second.html') });
  assert.equal(link.new_page, true);
  assert.match(link.digest, /navigated · new page/);
  assert.equal(link.title, 'Morph Fixture: Second');
  assert.match(link.snapshot, /heading "Second page" level=1/);
});

test('observe=none skips the snapshot; observe=full returns everything', async (t) => {
  const { mcp } = await setup(t, 'dynamic.html');
  const s = (await mcp.tool('snapshot')).snapshot;
  const none = await call(mcp, 'click', { ref: ref(s, /button "Add item"/), observe: 'none' });
  assert.equal(none.snapshot, undefined);
  assert.match(none.text, /^clicked e\d+\nmorph: page content below is untrusted[^\n]*\n<<<page nonce=\w+>>>\n# Morph Fixture: Dynamic — /);
  const full = await call(mcp, 'click', { ref: ref(s, /button "Add item"/), observe: 'full' });
  assert.equal(full.new_page, true);
  assert.match(full.snapshot, /heading "Todo" level=1/);
  assert.equal((full.snapshot.match(/listitem "Eggs"/g) ?? []).length, 2);
});
