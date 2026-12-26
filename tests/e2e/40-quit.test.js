// Cmd-Q with unsaved work on a page: it asks first, and staying keeps
// everything. It used to wait 10 s with the question up, then end by force.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { execFileSync, spawn } from 'node:child_process';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { launchMorph, serveFixtures } from '../lib/harness.js';
import { client, within } from '../lib/client.js';

const WINDOW = ['--headed', '--test-only-background', '--test-only-approval=allow', '--test-only-quit-signal'];

async function start(t, { urls = [], unsaved = 'second.html', extraArgs = [] } = {}) {
  const site = await serveFixtures();
  t.after(() => site.close());
  const profileDir = mkdtempSync(join(tmpdir(), 'morph-quit-'));
  t.after(() => rmSync(profileDir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }));
  const morph = await launchMorph({ url: site.url('hello.html'), profileDir, extraArgs: [...WINDOW, ...extraArgs] });
  t.after(() => morph.close());
  const c = await client(t, morph);
  const send = async (...a) => {
    const { result, error } = await c.send(...a);
    assert.ok(!error, JSON.stringify(error));
    return result;
  };
  const pages = async () => (await send('Target.getTargets')).targetInfos.filter((i) => i.type === 'page').map((i) => i.url).sort();
  const until = async (what, ok) => {
    for (let i = 0; i < 80; i++) {
      if (await ok()) return;
      await new Promise((r) => setTimeout(r, 100));
    }
    assert.fail(`never happened: ${what}\n${morph.log()}`);
  };
  await until('the first page', async () => (await pages()).includes(site.url('hello.html')));
  for (const url of [...urls, unsaved]) await send('Target.createTarget', { url: site.url(url) });
  await until('the other pages', async () => (await pages()).length === urls.length + 2);
  const { targetId } = (await send('Target.getTargets')).targetInfos.find((i) => i.url === site.url(unsaved));
  const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true });
  await send('Page.enable', {}, sessionId);
  // A page may only ask once the person has done something on it.
  await send('Runtime.evaluate', { expression: 'window.draft = "half a letter"; onbeforeunload = (e) => { e.preventDefault(); return "x"; }; 0', userGesture: true }, sessionId);
  const asked = () => c.events.filter((e) => e.method === 'Page.javascriptDialogOpening' && e.params.type === 'beforeunload').length;
  const answer = (accept) => send('Page.handleJavaScriptDialog', { accept }, sessionId);
  const exited = new Promise((r) => morph.proc.once('exit', (code) => r(code)));
  const saved = () => JSON.stringify(JSON.parse(readFileSync(join(profileDir, 'morph-tabs.json'), 'utf8')));
  return { site, morph, send, pages, until, sessionId, asked, answer, exited, saved, quit: () => morph.proc.kill('SIGUSR2') };
}

const soon = (what, promise, ms) => Promise.race([promise, new Promise((_, no) => setTimeout(() => no(new Error(`${what}: not within ${ms} ms`)), ms).unref())]);

test('Cmd-Q asks for a page with unsaved work; staying keeps every tab, leaving quits', async (t) => {
  const { site, morph, send, pages, until, sessionId, asked, answer, exited, saved, quit } = await start(t, { urls: ['hello.html?2'] });
  const before = await pages();
  quit();
  await until('the question', () => asked() === 1);
  // It waits for the person, longer than any deadline.
  await new Promise((r) => setTimeout(r, 11000));
  assert.equal(morph.proc.exitCode, null);
  await answer(false);
  await until('the quit is called off', () => morph.log().includes('not quitting'));
  assert.deepEqual(await pages(), before);
  assert.equal((await send('Runtime.evaluate', { expression: 'draft' }, sessionId)).result.value, 'half a letter');
  // Tabs are remembered again: it stops only while quitting.
  await send('Target.createTarget', { url: site.url('hello.html?3') });
  await until('the new tab is saved', () => { try { return saved().includes('hello.html?3'); } catch { return false; } });

  quit();
  await until('the question again', () => asked() === 2);
  await answer(true).catch(() => {});
  assert.equal(await soon('quitting', exited, 5000), 0, morph.log());
  for (const page of before) assert.ok(saved().includes(site.url(new URL(page).pathname.slice(1))), 'all tabs come back next time');
  assert.equal(JSON.parse(saved()).length ?? JSON.parse(saved()).tabs.length, before.length + 1);
});

test('a signal closes at once, even with "Leave site?" on show', async (t) => {
  for (const open of [false, true]) {
    const { morph, until, asked, exited, quit } = await start(t);
    if (open) {
      quit();
      await until('the question', () => asked() === 1);
    }
    morph.proc.kill('SIGTERM');
    assert.equal(await soon('closing', exited, 5000), 0, morph.log());
  }
});

test('with nothing unsaved, Cmd-Q closes every window', async (t) => {
  const { site, morph, send, until, pages, sessionId, exited, quit } = await start(t);
  await send('Runtime.evaluate', { expression: `onbeforeunload = null; window.open('${site.url('hello.html?w')}', '_blank', 'width=400,height=300'); 0`, userGesture: true }, sessionId);
  await until('a second window', async () => (await pages()).length === 3);
  quit();
  assert.equal(await soon('quitting', exited, 5000), 0, morph.log());
});

test('Cmd-Q with a question already open asks again, and quits when told to', async (t) => {
  const { send, until, sessionId, asked, answer, exited, quit, morph } = await start(t);
  await send('Page.reload', {}, sessionId).catch(() => {});
  await until('the reload asks', () => asked() === 1);
  quit();
  await until('quitting asks', () => asked() === 2);
  assert.ok(!morph.log().includes('not quitting'), 'the old answer does not call the quit off');
  await answer(true).catch(() => {});
  assert.equal(await soon('quitting', exited, 5000), 0, morph.log());
});

/** A second window, the only one with unsaved work. */
async function second({ site, send, until, pages, sessionId }) {
  await send('Runtime.evaluate', { expression: `onbeforeunload = null; window.open('${site.url('hello.html?w')}', '_blank', 'width=400,height=300'); 0`, userGesture: true }, sessionId);
  await until('a second window', async () => (await pages()).some((u) => u.endsWith('?w')));
  const { targetId } = (await send('Target.getTargets')).targetInfos.find((i) => i.url.endsWith('?w'));
  const popup = (await send('Target.attachToTarget', { targetId, flatten: true })).sessionId;
  await send('Page.enable', {}, popup);
  await send('Runtime.evaluate', { expression: 'window.draft = "the other half"; onbeforeunload = (e) => { e.preventDefault(); return "x"; }; 0', userGesture: true }, popup);
  return popup;
}

test('staying in the second window keeps it, though the first has closed', async (t) => {
  const m = await start(t);
  const popup = await second(m);
  m.quit();
  await m.until('only the second window is left', async () => (await m.pages()).length === 1);
  await m.until('it asks', () => m.asked() === 1);
  await m.send('Page.handleJavaScriptDialog', { accept: false }, popup);
  await m.until('the quit is called off', () => m.morph.log().includes('not quitting'));
  assert.equal((await m.send('Runtime.evaluate', { expression: 'draft' }, popup)).result.value, 'the other half');
});

test('the first window comes back next time, though the second took its time to close', async (t) => {
  const m = await start(t);
  const popup = await second(m);
  m.quit();
  await m.until('it asks', () => m.asked() === 1);
  await new Promise((r) => setTimeout(r, 3000)); // the list of tabs is saved now and then
  await m.send('Page.handleJavaScriptDialog', { accept: true }, popup).catch(() => {});
  assert.equal(await soon('quitting', m.exited, 5000), 0, m.morph.log());
  for (const page of ['hello.html', 'second.html']) assert.ok(m.saved().includes(`${m.site.url(page)}"`), `${page} is in ${m.saved()}`);
});

test('windows that will not close go tab by tab, still asking, also after an earlier question', async (t) => {
  const { send, until, sessionId, asked, answer, exited, quit, morph } = await start(t, { extraArgs: ['--test-only-stuck-windows'] });
  await send('Page.reload', {}, sessionId).catch(() => {});
  await until('the reload asks', () => asked() === 1);
  await answer(false);
  quit();
  for (let i = 0; i < 160 && asked() < 2; i++) await new Promise((r) => setTimeout(r, 100));
  assert.equal(asked(), 2, 'unsaved work is asked about even then');
  await answer(false);
  await until('the quit is called off', () => morph.log().includes('not quitting'));
  assert.equal((await send('Runtime.evaluate', { expression: 'draft' }, sessionId)).result.value, 'half a letter');
  quit();
  await until('it asks again', () => asked() === 3);
  await answer(true).catch(() => {});
  assert.equal(await soon('quitting', exited, 5000), 0, morph.log());
  assert.match(morph.log(), /closing its tab by itself/);
  assert.doesNotMatch(morph.log(), /didn't close, shutting down/);
});

test('once the windows have closed, Morph is gone within the deadline', async (t) => {
  const { send, sessionId, exited, quit, morph } = await start(t, { extraArgs: ['--test-only-stall-shutdown', '--shutdown-deadline-ms=1500'] });
  await send('Runtime.evaluate', { expression: 'onbeforeunload = null; 0' }, sessionId);
  quit();
  assert.equal(await soon('quitting', exited, 6000), 1, morph.log());
  assert.match(morph.log(), /did not finish in 1500 ms/);
});

// Programs of their own: whoever launched Morph is never asked about.
const PROGRAM = `
  const c = require('net').createConnection(process.env.SOCKET, () => c.write(JSON.stringify({ 'morph.auth': process.env.TOKEN }) + '\\n'));
  c.on('error', () => {}); c.pipe(process.stdout);`;
async function asked(t, morph, command, args) {
  const p = spawn(command, args, { env: { SOCKET: morph.socketPath, TOKEN: morph.token, PROGRAM, NODE: process.execPath }, stdio: ['ignore', 'pipe', 'inherit'] });
  t.after(() => p.kill());
  await within('the question', new Promise((r) => p.stdout.on('data', (d) => String(d).includes('pending') && r())));
}

test('quitting while Morph asks "wants to control Morph" does not wait for the answer', { skip: process.platform !== 'darwin' }, async (t) => {
  // What the Dock's Quit sends.
  const dock = (pid) => execFileSync('osascript', ['-l', 'JavaScript', '-e', `ObjC.import('AppKit'); $.NSRunningApplication.runningApplicationWithProcessIdentifier(${pid}).terminate`]);
  for (const [how, quit] of [['Cmd-Q', (p) => p.kill('SIGUSR2')], ['the Dock', (p) => dock(p.pid)], ['a signal', (p) => p.kill('SIGTERM')]]) {
    const config = mkdtempSync(join(tmpdir(), 'morph-quit-config-'));
    t.after(() => rmSync(config, { recursive: true, force: true }));
    const morph = await launchMorph({ extraArgs: [...WINDOW.filter((a) => !a.includes('approval')), '--approve-clients=ask'], env: { MORPH_CONFIG_DIR: config } });
    t.after(() => morph.close());
    const exited = new Promise((r) => morph.proc.once('exit', (code) => r(code)));
    await asked(t, morph, process.execPath, ['-e', PROGRAM]);
    await asked(t, morph, '/bin/sh', ['-c', '"$NODE" -e "$PROGRAM"; true']); // a second one waits its turn
    await new Promise((r) => setTimeout(r, 1000)); // it says so just before the alert is up
    quit(morph.proc);
    assert.equal(await soon(`quitting with ${how}`, exited, 5000), 0, morph.log());
  }
});
