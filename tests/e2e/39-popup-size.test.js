// A page's popup (a sign-in window, say) opens at the size it asked for, and
// can move and resize itself. A tab a page opened can't resize the window.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { launchMorph, serveFixtures } from '../lib/harness.js';
import { client } from '../lib/client.js';

const WINDOW = ['--headed', '--test-only-background', '--test-only-approval=allow'];

test('a popup gets the size and place its page asked for, and a tab changes nothing', { timeout: 60000 }, async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('hello.html'), extraArgs: WINDOW });
  t.after(() => morph.close());
  const c = await client(t, morph);
  const send = async (...a) => {
    const { result, error } = await c.send(...a);
    assert.ok(!error, JSON.stringify(error));
    return result;
  };
  const target = async (path) => (await send('Target.getTargets')).targetInfos.find((i) => i.url === site.url(path));
  let main;
  for (let i = 0; i < 50 && !(main = await target('hello.html')); i++) await new Promise((r) => setTimeout(r, 100));
  const { sessionId } = await send('Target.attachToTarget', { targetId: main.targetId, flatten: true });
  const run = async (expression) => (await send('Runtime.evaluate', { expression, userGesture: true, returnByValue: true }, sessionId)).result.value;

  const bounds = async (path) => {
    const found = await target(path);
    return found && (await send('Browser.getWindowForTarget', { targetId: found.targetId })).bounds;
  };
  /** Wait until the page's window is as `right` says; fails with what it was. */
  const settles = async (path, right, what) => {
    let b;
    for (let i = 0; i < 50; i++) {
      b = await bounds(path);
      if (b && right(b)) return b;
      await new Promise((r) => setTimeout(r, 100));
    }
    assert.fail(`${what}: ${JSON.stringify(b)}`);
  };
  const before = await bounds('hello.html');
  const open = (path, features = '') => run(`window.w = window.open('${site.url(path)}', '_blank', '${features}'); 0`);

  await open('second.html?popup', 'popup,width=500,height=400,left=120,top=140');
  // Taller than asked: the 400 is the page, without the window's bars.
  const popup = await settles('second.html?popup', (b) => b.width === 500 && b.height > 400 && b.height < 520, 'the size it asked for');
  assert.deepEqual([popup.left, popup.top], [120, 140]);
  assert.deepEqual(await run('[w.innerWidth, w.innerHeight]'), [500, 400]);

  await run('w.resizeTo(440, 460)');
  await settles('second.html?popup', (b) => b.width === 440 && b.height === 460, 'resizeTo');
  await run('w.moveTo(200, 220)');
  await settles('second.html?popup', (b) => b.left === 200 && b.top === 220 && b.width === 440, 'moveTo');
  await run('w.close()');

  await open('second.html?tab');
  await settles('second.html?tab', () => true, 'a tab opens');
  await run('w.resizeTo(300, 300); w.moveTo(5, 5)');
  await new Promise((r) => setTimeout(r, 500));
  assert.deepEqual(await bounds('hello.html'), before, 'the window is as it was');
});
