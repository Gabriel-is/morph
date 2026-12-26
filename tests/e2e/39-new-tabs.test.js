// In a window, a page's links and popups open where a person expects: a link
// in a new tab, a Cmd-clicked one in a tab behind, a sign-in popup in a window
// of the size it asked for. CEF's own way was a new window for each of them,
// and with Playwright attached the page froze.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { launchMorph, serveFixtures } from '../lib/harness.js';
import { client, within } from '../lib/client.js';

const WINDOW = ['--headed', '--test-only-background', '--test-only-approval=allow'];
const CMD = process.platform === 'darwin' ? 4 : 2;

async function start(t) {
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
  // Until its window is up, a page gets no clicks.
  const ready = () => run("document.visibilityState === 'visible' && performance.getEntriesByType('paint').length > 0");
  for (let i = 0; i < 50 && !(await ready()); i++) await new Promise((r) => setTimeout(r, 100));
  assert.ok(await ready(), 'the first page is on show');

  const where = async (path) => {
    const found = await target(path);
    return found && send('Browser.getWindowForTarget', { targetId: found.targetId });
  };
  const bounds = async (path) => (await where(path))?.bounds;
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
  const windowOf = async (path) => {
    await settles(path, () => true, `${path} opens`);
    return (await where(path)).windowId;
  };
  /** Click what `html` shows. */
  const click = async (html, modifiers = 0) => {
    await run(`document.body.innerHTML = ${JSON.stringify(html)}; document.body.firstChild.style = 'position:fixed;left:0;top:0;width:200px;height:80px'; 0`);
    for (const type of ['mousePressed', 'mouseReleased']) await send('Input.dispatchMouseEvent', { type, x: 50, y: 40, button: 'left', clickCount: 1, modifiers }, sessionId);
  };
  const button = (path, features = '') => `<button onclick="window.w = window.open('${site.url(path)}', '_blank', '${features}')">open</button>`;
  const link = (path, more = '') => `<a href="${site.url(path)}" ${more}>go</a>`;
  return { site, morph, send, target, run, bounds, settles, windowOf, click, button, link };
}

test('a link opens in a tab, a Cmd-clicked one behind, a Shift-clicked one in a window', async (t) => {
  const { morph, run, bounds, windowOf, click, button, link, send, target } = await start(t);
  const main = await windowOf('hello.html');
  const before = await bounds('hello.html');
  const seen = () => run('document.visibilityState');
  const back = async () => {
    await send('Target.activateTarget', { targetId: (await target('hello.html')).targetId });
    for (let i = 0; i < 50 && (await seen()) !== 'visible'; i++) await new Promise((r) => setTimeout(r, 100));
    assert.equal(await seen(), 'visible');
  };
  const cases = [
    ['a new-tab link', link('second.html?1', 'target="_blank"'), 0, 'hidden'],
    ['one that keeps its opener', link('second.html?2', 'target="_blank" rel="opener"'), 0, 'hidden'],
    ['window.open', button('second.html?3'), 0, 'hidden'],
    ['Cmd-click', link('second.html?4'), CMD, 'visible'],
    ['Cmd-click on a new-tab link', link('second.html?5', 'target="_blank"'), CMD, 'visible'],
    ['Cmd-click on a sized popup', button('second.html?6', 'width=500,height=400'), CMD, 'visible'],
  ];
  for (const [i, [what, html, modifiers, then]] of cases.entries()) {
    await click(html, modifiers);
    assert.equal(await windowOf(`second.html?${i + 1}`), main, `${what}: a tab in the same window`);
    for (let n = 0; n < 20 && (await seen()) !== then; n++) await new Promise((r) => setTimeout(r, 100));
    assert.equal(await seen(), then, `${what}: this tab is now ${then}`);
    await back();
  }
  await click(link('second.html?7'), 8);
  assert.notEqual(await windowOf('second.html?7'), main, 'Shift-click: a window');
  assert.deepEqual(await bounds('hello.html'), before, 'the window is as it was');
  // Every one of them is known, so Morph waits for them all and quits cleanly.
  const { code } = await morph.close();
  assert.equal(code, 0, morph.log());
  assert.doesNotMatch(morph.log(), /did not finish|without saying so/);
});

test('a popup gets the size and place its page asked for, and a tab changes nothing', async (t) => {
  const { site, run, bounds, settles } = await start(t);
  const before = await bounds('hello.html');
  const open = (path, features = '') => run(`window.w = window.open('${site.url(path)}', '_blank', '${features}'); 0`);

  await open('second.html?popup', 'popup,width=500,height=400,left=120,top=140');
  // Taller than asked: the 400 is the page, without the window's bars.
  const popup = await settles('second.html?popup', (b) => b.width === 500 && b.height > 400 && b.height < 520, 'the size it asked for');
  assert.deepEqual([popup.left, popup.top], [120, 140]);
  const [w, h] = await run('[w.innerWidth, w.innerHeight]');
  assert.ok(w === 500 && Math.abs(h - 400) <= 1, `${w}x${h}`); // Chromium rounds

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

test('with Playwright attached, opening a tab freezes nothing', async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('hello.html'), loopback: true, extraArgs: WINDOW });
  t.after(() => morph.close());
  const browser = await morph.connectPlaywright();
  const context = browser.contexts()[0];
  const page = context.pages()[0];
  for (const features of ['', 'popup,width=500,height=400']) {
    const popped = page.waitForEvent('popup', { timeout: 10000 });
    popped.catch(() => {});
    assert.equal(await within('window.open', page.evaluate(([u, f]) => Boolean(window.open(u, '_blank', f)), [site.url(`second.html?${features.length}`), features])), true);
    const popup = await popped;
    await popup.waitForURL(/second/, { timeout: 10000 });
    assert.equal(await within('the popup', popup.evaluate(() => Boolean(window.opener))), true);
    await within('closing it', popup.close());
    assert.equal(await within('the opener', page.title()), 'Morph Fixture: Hello');
  }
});
