// A page opens a tab while a client has auto-attach on, as Playwright always
// does. Off-screen, Chromium then paused the new tab for good, and the page
// that opened it (same process) with it: a sign-in popup froze both.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createConnection } from 'node:net';
import { launchMorph, serveFixtures } from '../lib/harness.js';

const TITLE = 'Morph Fixture: Hello';

async function open(t, opts = {}) {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('hello.html'), ...opts });
  t.after(() => morph.close());
  return { site, morph };
}

const within = (what, promise, ms = 10000) => {
  let timer;
  const late = new Promise((_, no) => { timer = setTimeout(() => no(new Error(`${what}: nothing after ${ms} ms`)), ms); });
  return Promise.race([promise, late]).finally(() => clearTimeout(timer));
};

async function playwright(t) {
  const { site, morph } = await open(t, { loopback: true });
  const browser = await morph.connectPlaywright();
  t.after(() => browser.close());
  const page = browser.contexts()[0].pages().find((p) => p.url() === site.url('hello.html'));
  assert.ok(page, 'the page that was already open must be there as soon as Playwright connects');
  return { site, browser, page };
}

test('Playwright: window.open loads the new tab, linked to its opener, and freezes nothing', async (t) => {
  const { site, page } = await playwright(t);
  const popped = page.waitForEvent('popup', { timeout: 10000 });
  popped.catch(() => {});
  assert.equal(await within('window.open', page.evaluate((u) => Boolean(window.open(u)), site.url('second.html'))), true);
  const popup = await popped;
  await popup.waitForURL(site.url('second.html'), { timeout: 10000 });
  assert.equal(await within('the opener', page.title()), TITLE);
  // What a sign-in popup does when it's done.
  assert.equal(await within('the popup', popup.evaluate(() => { window.opener.signedIn = 'yes'; return document.readyState; })), 'complete');
  assert.equal(await page.evaluate(() => window.signedIn), 'yes');
  await within('closing the popup', popup.close());
  assert.equal(await within('the opener', page.title()), TITLE);
});

test('Playwright: a clicked link that opens a tab works, with and without an opener', async (t) => {
  const { site, page } = await playwright(t);
  for (const rel of ['opener', 'noopener']) {
    await page.evaluate(([u, r]) => { document.body.innerHTML = `<a target="_blank" rel="${r}" href="${u}">go</a>`; }, [site.url(`second.html?${rel}`), rel]);
    const popped = page.waitForEvent('popup', { timeout: 10000 });
    popped.catch(() => {});
    await page.click('a', { timeout: 10000 });
    const popup = await popped;
    await popup.waitForURL(site.url(`second.html?${rel}`), { timeout: 10000 });
    assert.equal(await popup.evaluate(() => Boolean(window.opener)), rel === 'opener');
    assert.equal(await within('the opener', page.title()), TITLE);
  }
});

test('Playwright: context.newPage still works', async (t) => {
  const { site, browser } = await playwright(t);
  const page = await within('newPage', browser.contexts()[0].newPage());
  await page.goto(site.url('second.html'));
  assert.equal(page.url(), site.url('second.html'));
  await within('closing it', page.close());
});

/** A raw CDP client on Morph's socket that remembers every event. */
async function client(t, morph) {
  const c = createConnection(morph.socketPath);
  t.after(() => c.destroy());
  const events = [];
  const waiting = new Map();
  let buf = '';
  let id = 0;
  let ready;
  const authed = new Promise((r) => (ready = r));
  c.on('data', (d) => {
    buf += d;
    for (let nl; (nl = buf.indexOf('\n')) >= 0; buf = buf.slice(nl + 1)) {
      const m = JSON.parse(buf.slice(0, nl));
      if (m['morph.auth']) ready();
      else if ('id' in m) waiting.get(m.id)?.(m);
      else events.push(m);
    }
  });
  await new Promise((r) => c.once('connect', r));
  c.write(`${JSON.stringify({ 'morph.auth': morph.token })}\n`);
  await within('auth', authed);
  const send = (method, params = {}, sessionId) => within(method, new Promise((r) => {
    waiting.set(++id, r);
    c.write(`${JSON.stringify({ id, method, params, sessionId })}\n`);
  }));
  const attached = () => events.filter((e) => e.method === 'Target.attachedToTarget' && e.params.targetInfo.type === 'page').map((e) => e.params);
  return { send, events, attached, end: () => c.destroy() };
}

const until = async (what, ok) => {
  for (let i = 0; i < 100; i++) {
    if (ok()) return;
    await new Promise((r) => setTimeout(r, 50));
  }
  assert.fail(`never happened: ${what}`);
};

test('auto-attach belongs to each client: on, off, and gone with it', async (t) => {
  const { site, morph } = await open(t);
  const [a, b] = [await client(t, morph), await client(t, morph)];
  const on = { autoAttach: true, waitForDebuggerOnStart: false, flatten: true };
  assert.deepEqual((await a.send('Target.setAutoAttach', on)).result, {});
  // As Chromium does it: pages already open come before the reply.
  assert.equal(a.attached().length, 1);
  assert.equal(b.attached().length, 0, 'the other client asked for nothing');
  await b.send('Target.setAutoAttach', on);
  await b.send('Target.setAutoAttach', on); // again: nothing is attached twice
  assert.equal(b.attached().length, 1);
  assert.notEqual(a.attached()[0].sessionId, b.attached()[0].sessionId);

  // Each gets its own session for a new tab, once.
  await a.send('Target.createTarget', { url: site.url('second.html') });
  await until('both clients attach to the new tab', () => a.attached().length === 2 && b.attached().length === 2);
  const title = async (c) => (await c.send('Runtime.evaluate', { expression: '1 + 1' }, c.attached()[1].sessionId)).result.result.value;
  assert.deepEqual([await title(a), await title(b)], [2, 2]);

  // Off: its sessions end, new tabs are left alone, and the other carries on.
  assert.deepEqual((await a.send('Target.setAutoAttach', { ...on, autoAttach: false })).result, {});
  assert.ok((await a.send('Runtime.evaluate', { expression: '1' }, a.attached()[1].sessionId)).error);
  await b.send('Target.createTarget', { url: site.url('second.html?2') });
  await until('the other client attaches', () => b.attached().length === 3);
  assert.equal(a.attached().length, 2);
  a.end();
  await b.send('Target.createTarget', { url: site.url('second.html?3') });
  await until('the other client still attaches', () => b.attached().length === 4);

  // The hub's own bookkeeping never reaches a client.
  for (const e of [...a.events, ...b.events]) {
    assert.notEqual(e.method, 'Target.targetCreated', 'nobody asked for discovery');
    if (e.method === 'Target.attachedToTarget') assert.notEqual(e.params.targetInfo.type, 'browser');
  }
  onlyItsOwn(a, 'the first client');
  onlyItsOwn(b, 'the second client');
});

/** Every session a client hears the end of is one it was given. */
function onlyItsOwn(c, who) {
  const known = new Set(c.events.filter((e) => e.method === 'Target.attachedToTarget').map((e) => e.params.sessionId));
  for (const e of c.events) {
    if (e.method === 'Target.detachedFromTarget') assert.ok(known.has(e.params.sessionId), `${who} heard of a session it never had`);
  }
}

test('a client that leaves takes its sessions with it, unheard by the others', async (t) => {
  const { morph } = await open(t);
  const stays = await client(t, morph);
  const { targetInfos } = (await stays.send('Target.getTargets')).result;
  const { targetId } = targetInfos.find((i) => i.type === 'page');
  const on = { autoAttach: true, waitForDebuggerOnStart: false, flatten: true };
  await stays.send('Target.setAutoAttach', on);
  for (let i = 0; i < 5; i++) {
    const leaves = await client(t, morph);
    await leaves.send('Target.setAutoAttach', on);
    await leaves.send('Target.attachToTarget', { targetId, flatten: true });
    // And one still on its way when it goes.
    leaves.send('Target.attachToTarget', { targetId, flatten: true }).catch(() => {});
    leaves.end();
  }
  await new Promise((r) => setTimeout(r, 500));
  assert.equal(stays.attached().length, 1, 'only its own session');
  onlyItsOwn(stays, 'the client that stayed');
  const mine = await stays.send('Runtime.evaluate', { expression: '1 + 1' }, stays.attached()[0].sessionId);
  assert.equal(mine.result.result.value, 2);
});
