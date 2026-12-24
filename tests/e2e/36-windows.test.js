// Windows opened from Chromium's own menu are Morph's too: trackers are blocked
// there, private or not, and they don't hold up quitting.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { launchMorph, serveFixtures } from '../lib/harness.js';

const WINDOW = ['--headed', '--test-only-background', '--test-only-approval=allow'];

/** Ask for a tracker from the page, and say how that ended. Nothing is sent when it's blocked. */
async function tracker(cdp, targetId) {
  const { sessionId } = await cdp.send('Target.attachToTarget', { targetId, flatten: false });
  const failed = new Promise((resolve) => {
    cdp.on('Target.receivedMessageFromTarget', (e) => {
      const m = JSON.parse(e.message);
      if (e.sessionId !== sessionId) return;
      if (m.method === 'Network.loadingFailed') resolve(m.params.blockedReason ?? m.params.errorText);
      if (m.method === 'Network.responseReceived' && m.params.type === 'Image') resolve('loaded');
    });
  });
  const send = (id, method, params = {}) => cdp.send('Target.sendMessageToTarget', { sessionId, message: JSON.stringify({ id, method, params }) });
  await send(1, 'Network.enable');
  await send(2, 'Runtime.evaluate', { expression: "new Image().src = 'https://www.google-analytics.com/collect?v=1'" });
  return Promise.race([failed, new Promise((r) => setTimeout(r, 8000, 'no answer'))]);
}

test('a new window and a private one block trackers, and Morph quits at once', async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('hello.html'), loopback: true, extraArgs: WINDOW });
  t.after(() => morph.close());
  const browser = await morph.connectPlaywright();
  const cdp = await browser.newBrowserCDPSession();
  const { browserContextId } = await cdp.send('Target.createBrowserContext');
  for (const [what, params] of [['tab', {}], ['window', { newWindow: true }], ['private window', { newWindow: true, browserContextId }]]) {
    const { targetId } = await cdp.send('Target.createTarget', { url: site.url('second.html'), ...params });
    await new Promise((r) => setTimeout(r, 1000));
    assert.match(await tracker(cdp, targetId), /ERR_BLOCKED_BY_CLIENT|ERR_ABORTED|inspector/, what);
  }
  await browser.close();
  const started = Date.now();
  const { code, forced } = await morph.close();
  assert.deepEqual({ code, forced }, { code: 0, forced: false }, morph.log());
  assert.ok(Date.now() - started < 8000, 'before the shutdown deadline');
});

test('signing in from a private window never offers to keep the site', async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('hello.html'), loopback: true, extraArgs: [...WINDOW, '--test-only-keep-answer=keep'] });
  t.after(() => morph.close());
  const browser = await morph.connectPlaywright();
  const cdp = await browser.newBrowserCDPSession();
  // Not through Playwright's pages: it can't attach to a private one here.
  const signIn = async (params) => {
    const { targetId } = await cdp.send('Target.createTarget', { url: site.url('tracking/login.html'), newWindow: true, ...params });
    await new Promise((r) => setTimeout(r, 1500));
    const { sessionId } = await cdp.send('Target.attachToTarget', { targetId, flatten: false });
    const click = "[...document.querySelectorAll('button')].find((b) => b.textContent.includes('Sign in')).click()";
    const message = JSON.stringify({ id: 1, method: 'Runtime.evaluate', params: { expression: click, userGesture: true } });
    await cdp.send('Target.sendMessageToTarget', { sessionId, message });
    await new Promise((r) => setTimeout(r, 1500));
    const { cookies } = await cdp.send('Storage.getCookies', params);
    assert.ok(cookies.some((c) => c.name === 'sid'), 'signed in');
  };
  await signIn({ browserContextId: (await cdp.send('Target.createBrowserContext')).browserContextId });
  assert.doesNotMatch(morph.log(), /keeping 127/);
  await signIn({});
  assert.match(morph.log(), /keeping 127\.0\.0\.1's cookies/, 'the same in a normal window does');
});
