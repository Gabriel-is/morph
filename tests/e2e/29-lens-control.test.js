// Page remixing, bite L4 (docs/design/lenses.md): the window says when a page
// is remixed, "Show original" is one click away, and kept lenses can be
// listed and forgotten. Off-screen runs have no window to draw in, so these
// read what the mark would say and press it through Morph.testPressMark,
// which exists only with --test-only-keep-answer.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, mkdirSync, writeFileSync, existsSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { launchMorph, serveFixtures, connectBridge } from '../lib/harness.js';

const RED = 'body { background: rgb(9, 0, 0) !important }';
const background = (page) => page.evaluate(() => getComputedStyle(document.body).backgroundColor);

async function setup(t, { calls, extraArgs = ['--test-only-keep-answer=keep'] } = {}) {
  const site = await serveFixtures();
  t.after(() => site.close());
  const host = new URL(site.base).host;
  const profileDir = mkdtempSync(join(tmpdir(), 'morph-test-'));
  const file = join(profileDir, 'lenses', `${host.replace(':', '+')}.json`);
  if (calls) {
    mkdirSync(join(profileDir, 'lenses'));
    writeFileSync(file, JSON.stringify({ version: 1, site: host, calls }));
  }
  const morph = await launchMorph({ url: site.url('lens.html'), loopback: true, profileDir, extraArgs });
  t.after(() => rmSync(profileDir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }));
  t.after(() => morph.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  const pw = await morph.connectPlaywright();
  t.after(() => pw.close());
  const page = pw.contexts()[0].pages()[0];
  await page.waitForLoadState('load');
  const cdp = await pw.newBrowserCDPSession();
  const marks = async () => (await cdp.send('Morph.listLenses')).open;
  /** Wait for the mark to say this (undefined: no mark). */
  const says = async (want, why) => {
    let got;
    for (let i = 0; i < 40; i++) {
      got = (await marks())[0]?.says;
      if (got === want) return;
      await new Promise((r) => setTimeout(r, 100));
    }
    assert.equal(got, want, why ?? `the mark says ${got}, not ${want}`);
  };
  const press = async () => cdp.send('Morph.testPressMark', { id: (await marks())[0].id });
  return { site, host, profileDir, file, morph, mcp, page, cdp, marks, says, press };
}

test("the window says when an agent remixed the page, and the person can put it back and forth", async (t) => {
  const { site, mcp, page, says, press } = await setup(t);
  await says(undefined, 'an ordinary page');
  await mcp.tool('apply_lens', { css: RED, changes: [{ do: 'text', selector: 'h1', text: 'Mine' }] });
  await says('Remixed');
  await press();
  await says('Original');
  assert.equal(await background(page), 'rgb(255, 255, 255)');
  assert.equal(await page.textContent('h1'), 'Daily Signal');
  assert.equal((await mcp.tool('snapshot')).remixed, false);
  await press();
  await says('Remixed');
  assert.equal(await background(page), 'rgb(9, 0, 0)');
  assert.equal(await page.textContent('h1'), 'Mine');
  await mcp.tool('remove_lens');
  await says(undefined, 'the agent took it off');

  await mcp.tool('apply_lens', { css: RED });
  await says('Remixed');
  await page.goto(site.url('hello.html'));
  await says(undefined, 'another page');
  await page.goBack({ waitUntil: 'commit' });
  await says((await background(page)) === 'rgb(9, 0, 0)' ? 'Remixed' : undefined, 'Back, whether or not Chromium kept the page');
});

test("a remix with a ref can be taken off but not put back", async (t) => {
  const { mcp, says, press, page } = await setup(t);
  const { snapshot } = await mcp.tool('snapshot');
  await mcp.tool('apply_lens', { changes: [{ do: 'hide', ref: snapshot.match(/link "Link one".*ref=(e\d+)/)[1] }] });
  await says('Remixed');
  await press();
  await says(undefined);
  assert.equal(await page.isVisible('text=Link one'), true);
});

test('kept lenses are listed with how well they fit, and can be forgotten', async (t) => {
  const { host, file, mcp, page, says, morph } = await setup(t, { calls: [{ css: `${RED} .gone { color: red }`, changes: [{ do: 'hide', selector: '#promo' }] }] });
  await says('Remixed');
  await new Promise((r) => setTimeout(r, 1300)); // counted a second after the page has loaded
  const { kept } = await mcp.tool('list_lenses');
  assert.deepEqual(kept, [{ site: host, does: 'new styling, 1 part hidden', last_visit: { rules: 3, matched: 2 } }]);

  await assert.rejects(mcp.tool('forget_lens', { site: 'other.example' }), /no kept remix/);
  await mcp.tool('forget_lens', { site: host });
  assert.match(morph.log(), /is no longer kept/);
  assert.deepEqual((await mcp.tool('list_lenses')).kept, []);
  assert.ok(!existsSync(file) && existsSync(`${file}.forgotten`), 'a mistake can be undone by hand');
  await page.reload();
  assert.equal(await background(page), 'rgb(255, 255, 255)');
  await says(undefined);
});

test("how well a kept lens fits is never another lens's result", async (t) => {
  const { mcp, page, says, press } = await setup(t, { calls: [{ css: '.gone { color: red }', changes: [] }] });
  const settle = () => new Promise((r) => setTimeout(r, 1300));
  const fit = async () => (await mcp.tool('list_lenses')).kept[0].last_visit;
  await says('Remixed, but nothing here matches');
  assert.deepEqual(await fit(), { rules: 1, matched: 0 });

  // Another lens on the same visit, taken off and put back.
  await mcp.tool('remove_lens');
  await mcp.tool('apply_lens', { css: RED });
  await press();
  await says('Original');
  await press();
  await says('Remixed');
  await settle();
  assert.deepEqual(await fit(), { rules: 1, matched: 0 }, "an unsaved lens doesn't count");

  // Kept instead: nothing is known about it until the next visit.
  await mcp.tool('keep_lens');
  assert.equal(await fit(), null);
  await says('Remixed', "the old lens's result must not show for the new one");
  await page.reload();
  await settle();
  assert.deepEqual(await fit(), { rules: 1, matched: 1 });
});

test('a tab that still has the lens you replaced says nothing about the new one', async (t) => {
  const { site, host, page, says, cdp, marks, mcp } = await setup(t, { calls: [{ css: '.gone { color: red }', changes: [] }] });
  const settle = () => new Promise((r) => setTimeout(r, 1500));
  const fit = async () => (await mcp.tool('list_lenses')).kept[0].last_visit;
  await says('Remixed, but nothing here matches');
  await page.reload(); // counts again in a second
  await says('Remixed');
  await cdp.send('Morph.keepLens', { site: host, calls: [{ css: RED, changes: [] }] });
  await settle();
  assert.equal(await fit(), null, "the old lens's late count");
  await says('Remixed');
  // Taking it off and putting it back counts it again.
  for (const want of ['Original', 'Remixed']) {
    await cdp.send('Morph.testPressMark', { id: (await marks())[0].id });
    await says(want);
  }
  await settle();
  assert.equal(await fit(), null, "the old lens's new count");
  await page.goto(site.url('lens.html'));
  await settle();
  assert.deepEqual(await fit(), { rules: 1, matched: 1 });
});

test('a kept lens that no longer fits the site says so', async (t) => {
  const { says } = await setup(t, { calls: [{ css: '.gone { color: red }', changes: [{ do: 'hide', selector: '.gone-too' }] }] });
  await says('Remixed, but nothing here matches');
});

test('the page cannot reach the mark, and pressing it is only for people outside tests', async (t) => {
  const { page, mcp, says, cdp } = await setup(t, { extraArgs: [] });
  assert.equal(await page.evaluate(() => typeof globalThis.__morphSays), 'undefined');
  await mcp.tool('apply_lens', { css: RED });
  await says('Remixed');
  await assert.rejects(cdp.send('Morph.testPressMark', { id: 1 }), /wasn't found/);
});
