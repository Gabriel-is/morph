// Task 4: click(ref) and type(ref, text), acting by ref only.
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
  return { site, morph, mcp };
}

/** Ref of the first snapshot line matching `re`. */
function ref(snapshot, re) {
  const line = snapshot.split('\n').find((l) => re.test(l));
  assert.ok(line, `no line matching ${re} in:\n${snapshot}`);
  return line.match(/ref=(e\d+)/)[1];
}

test('fill and submit the signup form end to end', async (t) => {
  const { mcp, site } = await setup(t, 'form.html');
  const { snapshot } = await mcp.tool('snapshot');

  await mcp.tool('type', { ref: ref(snapshot, /textbox "Full name"/), text: 'Ada Lovelace' });
  await mcp.tool('type', { ref: ref(snapshot, /textbox "Email"/), text: 'ada@example.test' });
  await mcp.tool('select_option', { ref: ref(snapshot, /combobox "Plan"/), option: 'Pro' });
  await mcp.tool('type', { ref: ref(snapshot, /textbox "About you"/), text: 'Wrote the first program.' });
  const check = await mcp.tool('click', { ref: ref(snapshot, /checkbox "I agree/) });
  assert.equal(check.navigated, false);

  // The snapshot reflects the filled state before submitting.
  const filled = (await mcp.tool('snapshot')).snapshot;
  assert.match(filled, /textbox "Email" value="ada@example.test" required ref=/);
  assert.match(filled, /combobox "Plan" value="Pro"/);
  assert.match(filled, /checkbox "I agree to the terms" checked ref=/);

  const done = await mcp.tool('click', { ref: ref(snapshot, /button "Create account"/) });
  assert.equal(done.navigated, true);
  assert.equal(done.title, 'Submitted');
  assert.equal(done.url, site.url('submit'));

  assert.equal(site.posts.length, 1);
  const body = site.posts[0].body;
  assert.equal(body.get('name'), 'Ada Lovelace');
  assert.equal(body.get('email'), 'ada@example.test');
  assert.equal(body.get('plan'), 'pro');
  assert.equal(body.get('bio'), 'Wrote the first program.');
  assert.equal(body.get('tos'), 'on');
});

test('type replaces existing text and submit=true presses Enter', async (t) => {
  const { mcp, site } = await setup(t, 'form.html');
  const { snapshot } = await mcp.tool('snapshot');
  const name = ref(snapshot, /textbox "Full name"/);
  await mcp.tool('type', { ref: name, text: 'first' });
  await mcp.tool('type', { ref: name, text: ' draft', clear: false });
  assert.match((await mcp.tool('snapshot')).snapshot, /textbox "Full name" value="first draft"/);
  await mcp.tool('type', { ref: name, text: 'Grace Hopper' });
  await mcp.tool('type', { ref: ref(snapshot, /textbox "Email"/), text: 'grace@example.test' });
  await mcp.tool('click', { ref: ref(snapshot, /checkbox "I agree/) });
  const r = await mcp.tool('type', { ref: ref(snapshot, /textbox "Email"/), text: 'grace@example.test', submit: true });
  assert.equal(r.navigated, true);
  assert.equal(site.posts[0].body.get('name'), 'Grace Hopper');
});

test('clicking a covered element fails with a reason, then works once uncovered', async (t) => {
  const { mcp } = await setup(t, 'overlay.html');
  const { snapshot } = await mcp.tool('snapshot');
  const buy = ref(snapshot, /button "Buy now"/);
  const blocked = await mcp.client.callTool({ name: 'click', arguments: { ref: buy } });
  assert.equal(blocked.isError, true);
  assert.match(blocked.content[0].text, /covered by another element/);

  await mcp.tool('click', { ref: ref(snapshot, /button "Dismiss"/) });
  const ok = await mcp.tool('click', { ref: buy });
  assert.equal(ok.title, 'clicked');
});

test('stale and unknown refs are rejected with guidance', async (t) => {
  const { mcp, site } = await setup(t, 'form.html');
  const { snapshot } = await mcp.tool('snapshot');
  const btn = ref(snapshot, /button "Create account"/);
  const unknown = await mcp.client.callTool({ name: 'click', arguments: { ref: 'e999' } });
  assert.match(unknown.content[0].text, /unknown ref e999; take a new snapshot/);
  await mcp.tool('navigate', { url: site.url('hello.html') });
  const stale = await mcp.client.callTool({ name: 'click', arguments: { ref: btn } });
  assert.equal(stale.isError, true);
  assert.match(stale.content[0].text, /page changed since the snapshot that gave you e\d+/);
});

test('a ref from a previous page is rejected even if the new page has that many refs', async (t) => {
  const { mcp, site } = await setup(t, 'shop.html');
  const shop = (await mcp.tool('snapshot')).snapshot;
  const refs = shop.match(/ref=e\d+/g).map((x) => x.slice(4));
  await mcp.tool('navigate', { url: site.url('form.html') });
  for (const r of [refs[0], refs[2], refs[5]]) {
    const res = await mcp.client.callTool({ name: 'click', arguments: { ref: r } });
    assert.equal(res.isError, true, `${r} from shop.html was accepted on form.html`);
    assert.match(res.content[0].text, new RegExp(`page changed since the snapshot that gave you ${r}`));
  }
});

test('in-page anchors and #fragment navigation return promptly', async (t) => {
  const { mcp, site } = await setup(t, 'anchors.html');
  const s = (await mcp.tool('snapshot')).snapshot;
  let t0 = Date.now();
  const jump = await mcp.tool('click', { ref: ref(s, /link "Jump to pricing"/) });
  assert.ok(Date.now() - t0 < 5000, `anchor click took ${Date.now() - t0}ms`);
  assert.equal(jump.navigated, false);
  assert.match(jump.url, /#pricing$/);

  t0 = Date.now();
  const frag = await mcp.tool('navigate', { url: site.url('anchors.html#top') });
  assert.ok(Date.now() - t0 < 3000, `fragment navigate took ${Date.now() - t0}ms`);
  assert.equal(frag.navigated, false);

  const push = await mcp.tool('click', { ref: ref(s, /button "Push state"/) });
  assert.equal(push.navigated, false);
  assert.match(push.url, /\?tab=2$/);

  const real = await mcp.tool('click', { ref: ref(s, /link "Go to form"/) });
  assert.equal(real.navigated, true);
  assert.equal(real.title, 'Morph Fixture: Sign up');
});

test('type refuses non-text inputs and points to click', async (t) => {
  const { mcp } = await setup(t, 'form.html');
  const s = (await mcp.tool('snapshot')).snapshot;
  const r = await mcp.client.callTool({ name: 'type', arguments: { ref: ref(s, /checkbox "I agree/), text: 'x' } });
  assert.equal(r.isError, true);
  assert.match(r.content[0].text, /is a checkbox input; use click/);
});
