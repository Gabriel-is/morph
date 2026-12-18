// Task 3: compact accessibility snapshot with refs, and its token cost.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { launchMorph, serveFixtures, connectBridge } from '../lib/harness.js';
import { measure, METRIC_PAGES } from '../lib/metrics.js';

async function setup(t, page) {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url(page), loopback: true }); // the token test compares against Playwright
  t.after(() => morph.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  return { site, morph, mcp };
}

test('snapshot lists form controls with refs and no wrapper noise', async (t) => {
  const { mcp } = await setup(t, 'form.html');
  const { snapshot, refs } = await mcp.tool('snapshot');
  const lines = snapshot.trim().split('\n');
  const find = (re) => lines.find((l) => re.test(l));

  assert.match(find(/^heading /), /^heading "Create your account" level=1$/);
  assert.match(find(/textbox "Full name"/), /textbox "Full name" required ref=e\d+$/);
  assert.match(find(/textbox "Email"/), /required ref=e\d+$/);
  assert.match(find(/combobox "Plan"/), /value="Free" options=\["Free","Pro","Team"\] ref=e\d+$/);
  assert.match(find(/checkbox /), /checkbox "I agree to the terms" ref=e\d+$/);
  assert.match(find(/button /), /button "Create account" ref=e\d+$/);
  assert.match(find(/link /), /link "I already have an account" ref=e\d+$/);
  // Labels are folded into control names, wrappers vanish.
  assert.ok(!lines.some((l) => l.trim() === 'text "Full name"'), 'label text repeated');
  assert.ok(!lines.some((l) => /generic|LabelText|div/.test(l)), 'wrapper noise leaked');
  // Refs are unique.
  const ids = snapshot.match(/ref=e\d+/g);
  assert.equal(new Set(ids).size, ids.length);
  assert.equal(refs, ids.length);
});

test('refs are stable across snapshots and never reused on a new document', async (t) => {
  const { mcp, site } = await setup(t, 'form.html');
  const a = (await mcp.tool('snapshot')).snapshot;
  const b = (await mcp.tool('snapshot')).snapshot;
  assert.equal(a, b);
  const max = (s) => Math.max(...s.match(/ref=e(\d+)/g).map((x) => Number(x.slice(5))));
  await mcp.tool('navigate', { url: site.url('shop.html') });
  const c = (await mcp.tool('snapshot')).snapshot;
  const first = Math.min(...c.match(/ref=e(\d+)/g).map((x) => Number(x.slice(5))));
  assert.ok(first > max(a), `new document reused ref numbers (first e${first}, previous max e${max(a)})`);
});

test('interactive mode keeps table controls but drops cell text', async (t) => {
  const { mcp } = await setup(t, 'dashboard.html');
  const inter = (await mcp.tool('snapshot', { mode: 'interactive' })).snapshot;
  assert.match(inter, /^\s*row: \[button "Open INV-1001" ref=e\d+\]$/m);
  assert.doesNotMatch(inter, /Customer 1|\$\d|Number \|/);
});

test('interactive mode drops free text', async (t) => {
  const { mcp } = await setup(t, 'article.html');
  const full = (await mcp.tool('snapshot')).snapshot;
  const inter = (await mcp.tool('snapshot', { mode: 'interactive' })).snapshot;
  assert.match(full, /^\s*text "/m);
  assert.doesNotMatch(inter, /^\s*text "/m);
  assert.match(inter, /searchbox "Search articles" ref=e\d+/);
});

test('compact snapshot is far smaller than the raw a11y dump on all 5 fixtures', async (t) => {
  const { mcp, morph, site } = await setup(t, 'hello.html');
  for (const page of METRIC_PAGES) {
    const m = await measure(morph, mcp, site, page);
    assert.ok(m.refs > 0, `${page}: no refs`);
    assert.ok(m.full * 10 < m.raw, `${page}: full ${m.full} not < 10% of raw ${m.raw}`);
    assert.ok(m.full < m.aria, `${page}: full ${m.full} not below ariaSnapshot ${m.aria}`);
  }
});

test('snapshot waits for a page that is still loading instead of returning it empty', async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  // The server holds form.html for 1.5 s, like a slow site or a slow CI machine.
  const morph = await launchMorph({ url: `${site.url('form.html')}?delay=1500` });
  t.after(() => morph.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  const { snapshot } = await mcp.tool('snapshot'); // called while the page is still loading
  assert.match(snapshot, /button "Create account" ref=e\d+/, 'snapshot must show the loaded page');
});
