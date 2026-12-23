// Shell lifecycle: orderly shutdown on signals and a real on-disk profile.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { chmodSync, existsSync, mkdtempSync, rmSync, readdirSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { launchMorph, serveFixtures } from '../lib/harness.js';

test('SIGTERM shuts down cleanly and removes the auto-created profile', async () => {
  const morph = await launchMorph({ loopback: true, ownProfile: true });
  assert.match(morph.log(), /morph: \w+ surface/);
  const mine = () => readdirSync(tmpdir()).filter((n) => n.startsWith(`morph-profile-${morph.proc.pid}-`));
  const live = mine();
  assert.equal(live.length, 1, `expected one auto profile, found ${live}`);
  assert.equal(statSync(join(tmpdir(), live[0])).mode & 0o777, 0o700, 'auto profile must be owner-only');
  const { code, forced } = await morph.close();
  assert.equal(forced, false, 'needed SIGKILL');
  assert.equal(code, 0);
  assert.match(morph.log(), /morph: shut down/);
  assert.deepEqual(mine(), [], 'auto profile left behind');
});

test('--profile-dir persists storage across restarts (not in-memory)', async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const dir = mkdtempSync(join(tmpdir(), 'morph-persist-'));
  const browsers = [];
  const pageOf = async (morph) => {
    const b = await morph.connectPlaywright();
    const p = b.contexts()[0].pages().find((x) => x.url() === site.url('hello.html'));
    return { b, p };
  };

  const first = await launchMorph({ loopback: true, url: site.url('hello.html'), profileDir: dir });
  t.after(() => first.close()); // if anything below throws (a no-op once closed)
  let { b, p } = await pageOf(first);
  await p.evaluate(() => localStorage.setItem('morph', 'remembered'));
  await b.close();
  assert.equal((await first.close()).code, 0);
  assert.doesNotMatch(first.log(), /cache_path is invalid/);

  const second = await launchMorph({ loopback: true, url: site.url('hello.html'), profileDir: dir });
  t.after(() => second.close());
  try {
    ({ b, p } = await pageOf(second));
    browsers.push(b);
    assert.equal(await p.evaluate(() => localStorage.getItem('morph')), 'remembered');
  } finally {
    // Order matters: Morph must be fully down before its profile is removed.
    for (const x of browsers) await x.close().catch(() => {});
    await second.close();
    rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  }
});

test('a profile whose Local Storage folder lost its permissions is repaired and saves again', async (t) => {
  // Morph used to create its socket under a process-wide umask while Chromium
  // was running; a folder Chromium made in that instant came out 0600.
  const site = await serveFixtures();
  t.after(() => site.close());
  const dir = mkdtempSync(join(tmpdir(), 'morph-test-'));
  t.after(() => rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }));
  const store = join(dir, 'default', 'Local Storage');
  const visit = async (fn) => {
    const morph = await launchMorph({ loopback: true, url: site.url('hello.html'), profileDir: dir });
    t.after(() => morph.close());
    const b = await morph.connectPlaywright();
    const p = b.contexts()[0].pages().find((x) => x.url() === site.url('hello.html'));
    const value = await p.evaluate(fn);
    await b.close();
    assert.equal((await morph.close()).code, 0);
    return { value, log: morph.log() };
  };
  const first = await visit(() => localStorage.setItem('morph', 'before'));
  assert.doesNotMatch(first.log, /repaired/, 'a new profile needs no repair');
  chmodSync(store, 0o600);
  const second = await visit(() => localStorage.getItem('morph'));
  assert.match(second.log, /morph: repaired 1 unusable folder in the profile/);
  assert.equal(second.value, 'before', 'data from before the damage is back');
  assert.equal(statSync(store).mode & 0o777, 0o700);
});
