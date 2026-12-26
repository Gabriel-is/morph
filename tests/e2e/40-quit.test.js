// Cmd-Q with unsaved work on a page: it asks first, and staying keeps
// everything. It used to wait 10 s with the question up, then end by force.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { launchMorph, serveFixtures } from '../lib/harness.js';
import { client } from '../lib/client.js';

const WINDOW = ['--headed', '--test-only-background', '--test-only-approval=allow', '--test-only-quit-signal'];

async function start(t, { urls = [], unsaved = 'second.html' } = {}) {
  const site = await serveFixtures();
  t.after(() => site.close());
  const profileDir = mkdtempSync(join(tmpdir(), 'morph-quit-'));
  t.after(() => rmSync(profileDir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }));
  const morph = await launchMorph({ url: site.url('hello.html'), profileDir, extraArgs: WINDOW });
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

  quit();
  await until('the question again', () => asked() === 2);
  await answer(true).catch(() => {});
  assert.equal(await soon('quitting', exited, 5000), 0, morph.log());
  for (const page of before) assert.ok(saved().includes(site.url(new URL(page).pathname.slice(1))), 'all tabs come back next time');
  assert.equal(JSON.parse(saved()).length ?? JSON.parse(saved()).tabs.length, before.length);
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
