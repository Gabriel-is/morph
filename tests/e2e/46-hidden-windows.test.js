// Tests don't get in the way of whoever is using the Mac: their windows can't
// be seen and never take the focus (hide_windows in
// crates/shell/src/platform/mac.rs).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { launchMorph, serveFixtures, windowCounter } from '../lib/harness.js';
import { client } from '../lib/client.js';

const front = () => {
  const app = execFileSync('lsappinfo', ['front'], { encoding: 'utf8' }).trim();
  return Number(/\bpid"? ?= ?(\d+)/.exec(execFileSync('lsappinfo', ['info', '-only', 'pid', app], { encoding: 'utf8' }))?.[1]);
};

test('windows, popups and questions in tests are never seen or in front', { skip: process.platform !== 'darwin' || Boolean(process.env.MORPH_TEST_SHOW) }, async (t) => {
  const count = windowCounter(t);
  assert.ok(count(0, true) > 0, 'positive control: windows that show are counted');
  const site = await serveFixtures();
  t.after(() => site.close());
  // Without --test-only-background: the harness alone must do it.
  const morph = await launchMorph({ url: site.url('hello.html'), extraArgs: ['--headed', '--approve-clients=ask'] });
  t.after(() => morph.close());
  const { pid } = morph.proc;
  const check = async (what, windows) => {
    for (let i = 0; i < 100 && count(pid) < windows; i++) await new Promise((r) => setTimeout(r, 100));
    assert.ok(count(pid) >= windows, `${what}: only ${count(pid)} windows, not ${windows}`);
    for (let i = 0; i < 10; i++) {
      assert.equal(count(pid, true), 0, `${what} can be seen`);
      assert.notEqual(front(), pid, `${what} is in front`);
      await new Promise((r) => setTimeout(r, 100));
    }
  };
  assert.ok(front() > 0, 'positive control: some app is in front');
  await check('the window', 1);

  const { send, attached } = await client(t, morph);
  await send('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: false, flatten: true });
  for (let i = 0; i < 50 && !attached().length; i++) await new Promise((r) => setTimeout(r, 100));
  const { sessionId } = attached()[0];
  const before = count(pid);
  const value = async (expression) => (await send('Runtime.evaluate', { expression, userGesture: true, returnByValue: true }, sessionId)).result.result?.value;
  assert.equal(await value('document.visibilityState'), 'visible', 'the page runs as if it were seen');
  await value(`void window.open(${JSON.stringify(site.url('second.html'))}, '', 'width=400,height=300')`);
  await check('a popup', before + 1);

  // A program that isn't the one that started Morph brings up the question.
  const asked = count(pid);
  const program = "const c = require('net').createConnection(process.env.SOCKET, () => c.write(JSON.stringify({ 'morph.auth': process.env.TOKEN }) + '\\n')); c.on('error', () => {}); c.pipe(process.stdout);";
  const p = spawn(process.execPath, ['-e', program], { env: { SOCKET: morph.socketPath, TOKEN: morph.token }, stdio: 'ignore' });
  t.after(() => p.kill());
  await check('the question', asked + 1);
});
