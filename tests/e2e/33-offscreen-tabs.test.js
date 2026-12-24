// Off-screen means off-screen: a tab opened by a page or by a client never
// puts a window on the screen. It used to, and a client's tab also kept Morph
// from quitting until the shutdown deadline forced it.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { launchMorph, serveFixtures, ROOT } from '../lib/harness.js';

const mac = process.platform === 'darwin';

test('tabs opened off-screen have no window, are blocked like the rest, and let Morph quit', { skip: !mac }, async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'morph-windows-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const bin = join(dir, 'windows');
  execFileSync('cc', ['-o', bin, join(ROOT, 'tests/lib/windows.c'), '-framework', 'CoreGraphics', '-framework', 'CoreFoundation']);
  assert.ok(Number(execFileSync(bin)) > 0, 'the counter sees the windows there are');
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('hello.html'), loopback: true });
  t.after(() => morph.close());
  const windows = () => Number(execFileSync(bin, [String(morph.proc.pid)]));
  const pw = await morph.connectPlaywright();
  const context = pw.contexts()[0];
  const [first] = context.pages();
  assert.equal(windows(), 0, 'before any tab');

  const popped = first.waitForEvent('popup', { timeout: 10000 });
  popped.catch(() => {});
  await first.evaluate((u) => { window.open(u); }, site.url('second.html'));
  await (await popped).waitForLoadState();
  assert.equal(windows(), 0, 'a tab the page opened');

  const page = await context.newPage();
  await page.goto(site.url('second.html'));
  assert.equal(windows(), 0, 'a tab the client opened');

  // Morph's own blocker covers it: a tracker is refused, not just unreachable.
  const failure = page.waitForEvent('requestfailed', { timeout: 10000 });
  failure.catch(() => {});
  await page.evaluate(() => { new Image().src = 'https://www.google-analytics.com/collect?v=1'; });
  assert.match((await failure).failure().errorText, /ERR_BLOCKED_BY_CLIENT|ERR_ABORTED/);

  await pw.close();
  const started = Date.now();
  const { code, forced } = await morph.close();
  assert.deepEqual({ code, forced }, { code: 0, forced: false }, morph.log());
  assert.ok(Date.now() - started < 8000, 'quit before the shutdown deadline');
});
