// A test run leaves nothing in the temp folder, however it ends. Over 1,000
// folders had piled up: Morph's helpers write to a profile just after it's
// deleted, and a runner that is killed never gets to clean up.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { mkdtempSync, readdirSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { ROOT } from '../lib/harness.js';

const RUN = `
  import { mkdtempSync } from 'node:fs';
  import { tmpdir } from 'node:os';
  import { join } from 'node:path';
  import { launchMorph } from ${JSON.stringify(join(ROOT, 'tests/lib/harness.js'))};
  mkdtempSync(join(tmpdir(), 'morph-forgotten-')); // a test that doesn't clean up
  const morph = await launchMorph({ url: 'data:text/html,hi' });
  console.log('up');
  if (process.argv[1] === 'finish') { await morph.close(); process.exit(0); }
  setInterval(() => {}, 1000);
`;

for (const how of ['finish', 'SIGTERM', 'SIGKILL']) {
  test(`nothing is left in the temp folder after ${how}`, async (t) => {
    const tmp = mkdtempSync('/tmp/morph-left-'); // short: a socket path has to fit in it
    t.after(() => rmSync(tmp, { recursive: true, force: true }));
    const run = spawn(process.execPath, ['--input-type=module', '-e', RUN, how], { env: { ...process.env, TMPDIR: tmp }, stdio: ['ignore', 'pipe', 'inherit'] });
    t.after(() => run.kill('SIGKILL'));
    const gone = new Promise((r) => run.once('exit', r));
    await Promise.race([
      new Promise((r) => run.stdout.on('data', (d) => String(d).includes('up') && r())),
      gone.then(() => { if (how !== 'finish') throw new Error('it ended before Morph was up'); }),
    ]);
    assert.ok(how === 'finish' || readdirSync(tmp).length > 0, 'there is something to clean up');
    if (how !== 'finish') run.kill(how);
    await gone;
    // Empty, and still empty once the helpers have had their last word.
    const deadline = Date.now() + 25000;
    for (let clean = 0; clean < 8;) {
      const left = readdirSync(tmp);
      clean = left.length ? 0 : clean + 1;
      assert.ok(Date.now() < deadline, `still there: ${left}`);
      await new Promise((r) => setTimeout(r, 500));
    }
  });
}
