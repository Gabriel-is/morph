// Chromium keeps a copy of the whole app (it shares disk blocks until the app
// is rebuilt, then holds about 390 MB) for each running
// browser and deletes it at an orderly quit, so every kill or crash left one
// behind: 444 of them on one Mac. Morph turns that off (docs/design/daily-driver.md).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, readdirSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { launchMorph, morphBinary } from '../lib/harness.js';

const mac = process.platform === 'darwin';

/** The copies of this build. Its executable is a hard link in each, which
 * tells them from those of any other Morph running on this Mac. */
function copies() {
  const temp = execFileSync('getconf', ['DARWIN_USER_TEMP_DIR']).toString().trim();
  const dir = join(temp, '..', 'X', 'ai.my2b.morph.code_sign_clone');
  if (!existsSync(dir)) return [];
  const { ino } = statSync(morphBinary());
  return readdirSync(dir).filter((name) => ['morph.app', 'morph.app.bundle'].some((app) => {
    try { return statSync(join(dir, name, app, 'Contents/MacOS/morph')).ino === ino; } catch { return false; }
  }));
}

for (const how of ['a normal quit', 'SIGTERM', 'SIGKILL']) {
  test(`no copy of the app is left after ${how}`, { skip: !mac }, async (t) => {
    const before = copies();
    const fresh = () => copies().filter((c) => !before.includes(c));
    const morph = await launchMorph({ url: 'data:text/html,hi', loopback: true });
    t.after(() => morph.close());
    await new Promise((r) => setTimeout(r, 2000)); // it's made in the background after launch
    const running = fresh();
    if (how === 'a normal quit') {
      const pw = await morph.connectPlaywright();
      const gone = new Promise((r) => morph.proc.once('exit', r));
      await Promise.all(pw.contexts()[0].pages().map((p) => p.close())); // the last tab closing ends Morph
      await gone;
    } else {
      const gone = new Promise((r) => morph.proc.once('exit', r));
      morph.proc.kill(how);
      await gone;
    }
    await new Promise((r) => setTimeout(r, 2000)); // Chromium's own clean-up runs after exit
    assert.deepEqual(fresh(), [], 'left behind');
    assert.deepEqual(running, [], 'made while running');
  });
}
