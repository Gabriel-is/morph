// Security design bite 1 (lifecycle): hard exits, a shutdown deadline, and a
// startup sweeper for profiles left by crashed runs.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, writeFileSync, existsSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { launchMorph } from '../lib/harness.js';

const exitOf = (proc) => new Promise((r) => proc.once('exit', (code, signal) => r({ code, signal, at: Date.now() })));

test('startup sweeps temp profiles left by dead Morph processes, and keeps live ones', async () => {
  // Its own temp folder: any other Morph starting on this Mac sweeps the shared
  // one, and could get there first. Kept short for Chromium's socket path.
  const tmp = mkdtempSync('/tmp/morph-sw-');
  const dead = join(tmp, 'morph-profile-999999-deadbeef');   // pid 999999 is not running
  const live = join(tmp, `morph-profile-${process.pid}-cafe`); // the test runner itself is alive
  for (const d of [dead, live]) { mkdirSync(d, { recursive: true }); writeFileSync(join(d, 'Cookies'), 'x'); }
  try {
    const morph = await launchMorph({ ownProfile: true, env: { TMPDIR: tmp } });
    await morph.close();
    assert.equal(existsSync(dead), false, 'profile of a dead pid must be swept');
    assert.equal(existsSync(live), true, 'profile of a live pid must be kept');
    assert.match(morph.log(), /morph: swept 1 stale temp profile/);
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});

test('a second signal exits immediately with 130', async () => {
  const morph = await launchMorph({ ownProfile: true, extraArgs: ['--test-only-stall-shutdown'] });
  const exited = exitOf(morph.proc);
  morph.proc.kill('SIGTERM');
  await new Promise((r) => setTimeout(r, 300));
  const t0 = Date.now();
  morph.proc.kill('SIGTERM');
  const { code, at } = await exited;
  assert.equal(code, 130);
  assert.ok(at - t0 < 2000, `took ${at - t0} ms after the second signal`);
});

test('a stuck shutdown is cut off by the deadline', async () => {
  const morph = await launchMorph({ ownProfile: true, extraArgs: ['--test-only-stall-shutdown', '--shutdown-deadline-ms=1500'] });
  const exited = exitOf(morph.proc);
  const t0 = Date.now();
  morph.proc.kill('SIGTERM'); // the stalled close never finishes on its own
  const { code, at } = await exited;
  assert.equal(code, 1);
  assert.ok(at - t0 >= 1400 && at - t0 < 5000, `deadline fired after ${at - t0} ms`);
  assert.match(morph.log(), /shutdown did not finish in 1500 ms; exiting/);
});
