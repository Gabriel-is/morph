// The theme path end to end: node --test lab/sweater-mode/theme.test.js
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { launchMorph, serveFixtures, connectBridge } from '../../tests/lib/harness.js';

test('put on, keep, reload, show original, show remix, take off', async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const profileDir = mkdtempSync(join(tmpdir(), 'morph-test-'));
  const morph = await launchMorph({ url: site.url('lens.html'), loopback: true, profileDir, extraArgs: ['--test-only-keep-answer=keep'] });
  t.after(() => rmSync(profileDir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }));
  t.after(() => morph.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  const pw = await morph.connectPlaywright();
  t.after(() => pw.close());
  const page = pw.contexts()[0].pages()[0];
  const cdp = await pw.newBrowserCDPSession();
  const mark = async () => (await cdp.send('Morph.listLenses')).open[0];
  const until = async (f, why) => { for (let i = 0; i < 50; i++) { if (await f()) return; await new Promise((r) => setTimeout(r, 100)); } assert.fail(why); };
  const dressed = () => page.evaluate(() => document.querySelectorAll('[data-morph-yarn]').length > 3);
  const html = () => page.evaluate(() => document.documentElement.outerHTML);

  const original = await html();
  await assert.rejects(mcp.tool('apply_theme', { theme: 'constructor' }), /no theme called/);
  await assert.rejects(mcp.tool('apply_theme', { theme: 'sweater"); alert(1)' }), /no theme called/);
  assert.equal(await html(), original, 'a refused name changes nothing');

  await mcp.tool('apply_theme', { theme: 'sweater' });
  await until(dressed, 'dressed');
  assert.match((await mcp.tool('apply_theme', { theme: 'sweater' })).digest, /already/);
  assert.equal((await mcp.tool('snapshot')).remixed, true);
  await mcp.tool('remove_lens');
  assert.equal(await html(), original, 'taken off exactly');

  await mcp.tool('apply_theme', { theme: 'sweater' });
  const kept = await mcp.tool('keep_lens');
  assert.equal(kept.kept, true);
  const file = join(profileDir, 'lenses', `${kept.site.replace(':', '+')}.json`);
  assert.deepEqual(JSON.parse(readFileSync(file, 'utf8')).calls, [{ theme: 'sweater' }], 'the file only names it');

  await page.goto(site.url('lens.html'));
  await until(dressed, 'dressed on the next visit');
  await until(async () => (await mark())?.says === 'Remixed', 'the mark says so');
  await cdp.send('Morph.testPressMark', { id: (await mark()).id });
  await until(async () => !(await dressed()) && (await mark()).says === 'Original', 'show original');
  assert.equal(await page.evaluate(() => document.querySelectorAll('[data-morph-yarn]').length), 0);
  await cdp.send('Morph.testPressMark', { id: (await mark()).id });
  await until(dressed, 'show remix');
});
