// Newer ad lists are fetched while Morph runs, used at once, and kept for next
// time (crates/shell/src/lists.rs). From a local server here, never the real one.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { launchMorph, serveFixtures } from '../lib/harness.js';
import { client } from '../lib/client.js';

const WINDOW = ['--headed', '--test-only-background', '--test-only-approval=allow'];
// Tomorrow's, so newer than any the app comes with.
const NEWER = Number(new Date(Date.now() + 86400e3).toISOString().slice(0, 10).replaceAll('-', '') + '0000');
const list = (title, version = NEWER) => `[Adblock Plus 2.0]\n! Version: ${version}\n! Title: ${title}\n/fresh-ad.\n##.fresh-box\n`;

/** What easylist.to is to a real Morph. */
async function source(t, lists) {
  const asked = [];
  const server = createServer((req, res) => {
    asked.push({ url: req.url, cookie: req.headers.cookie });
    const body = lists[req.url.slice(1)];
    res.writeHead(body ? 200 : 404, { 'Set-Cookie': 'id=1' }).end(body ?? 'no');
  });
  await new Promise((r) => server.listen(0, '127.0.0.1', r));
  t.after(() => { server.close(); server.closeAllConnections(); });
  return { asked, flag: `--test-only-lists-from=http://127.0.0.1:${server.address().port}/` };
}

async function start(t, config, args) {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('hello.html'), extraArgs: [...WINDOW, ...args], env: { MORPH_CONFIG_DIR: config } });
  t.after(() => morph.close());
  const { send, attached } = await client(t, morph);
  await send('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: false, flatten: true });
  for (let i = 0; i < 50 && !attached().length; i++) await new Promise((r) => setTimeout(r, 100));
  const { sessionId } = attached()[0];
  const value = async (expression) => (await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true }, sessionId)).result.result?.value;
  const said = async (what) => {
    for (let i = 0; i < 150 && !morph.log().includes(what); i++) await new Promise((r) => setTimeout(r, 100));
    assert.ok(morph.log().includes(what), `never logged "${what}":\n${morph.log()}`);
  };
  const loads = () => value("fetch('/hello.html?/fresh-ad.js').then(() => true, () => false)");
  const settings = async () => {
    await send('Page.navigate', { url: 'chrome://settings/privacy' }, sessionId);
    for (let i = 0; i < 100; i++) {
      const text = await value("document.querySelector('#morph-lists')?.textContent").catch(() => null);
      if (text) return text;
      await new Promise((r) => setTimeout(r, 100));
    }
    assert.fail('nothing about the lists in settings');
  };
  return { morph, send, sessionId, value, said, loads, settings };
}

function folder(t) {
  const config = mkdtempSync(join(tmpdir(), 'morph-lists-'));
  t.after(() => rmSync(config, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }));
  return config;
}

test('newer lists are used at once, and next time; settings show their age', async (t) => {
  const config = folder(t);
  const from = await source(t, { 'easylist.txt': list('EasyList'), 'easyprivacy.txt': list('EasyPrivacy') });
  // A minute's grace, so the "before" is before.
  const old = await start(t, config, []);
  assert.equal(await old.loads(), true, 'the lists it came with let this through');
  assert.match(await old.settings(), /^Ads and trackers are blocked\. The lists are (from today|\d+ days? old)\.$/);
  await old.morph.close();

  const { said, loads, settings, morph } = await start(t, config, [from.flag]);
  await said(`ad lists updated: EasyList ${NEWER}, EasyPrivacy ${NEWER}`);
  assert.equal(await loads(), false, 'blocked without a restart');
  assert.match(await settings(), /The lists are from today\. Morph looks for newer ones every 4 days\./);
  assert.deepEqual(from.asked, [{ url: '/easylist.txt', cookie: undefined }, { url: '/easyprivacy.txt', cookie: undefined }]);
  await morph.close();

  const next = await start(t, config, [from.flag]);
  assert.match(next.morph.log(), new RegExp(`fetched lists \\(EasyList ${NEWER}`));
  assert.equal(await next.loads(), false);
  await new Promise((r) => setTimeout(r, 2000));
  assert.equal(from.asked.length, 2, 'not asked again so soon');
});

test('a bad or older list changes nothing', async (t) => {
  for (const [lists, why] of [
    [{ 'easylist.txt': '<html>Sign in to the Wi-Fi</html>', 'easyprivacy.txt': list('EasyPrivacy') }, "not updated: that isn't a filter list"],
    [{ 'easylist.txt': list('EasyList') }, "not updated: couldn't fetch easyprivacy.txt"],
    [{ 'easylist.txt': list('EasyList', 202001010000), 'easyprivacy.txt': list('EasyPrivacy', 202001010000) }, 'not updated: the ones in use are newer'],
    [{ 'easylist.txt': list('EasyList', 209901010000), 'easyprivacy.txt': list('EasyPrivacy', 209901010000) }, 'not updated: the date is wrong'],
    // One newer, one older: whoever serves them is behind.
    [{ 'easylist.txt': list('EasyList'), 'easyprivacy.txt': list('EasyPrivacy', 202001010000) }, 'not updated: the ones in use are newer'],
    [{ 'easylist.txt': list('EasyList') + '! filler\n'.repeat(200_000), 'easyprivacy.txt': list('EasyPrivacy') }, "not updated: couldn't fetch easylist.txt"],
  ]) {
    const config = folder(t);
    const from = await source(t, lists);
    const { said, loads, morph } = await start(t, config, [from.flag]);
    await said(why);
    assert.equal(await loads(), true);
    assert.equal(existsSync(join(config, 'Lists/latest')), false);
    assert.equal(existsSync(join(config, 'Lists/looked')), false, 'tried again in an hour');
    await morph.close();
  }
});

test("kept lists that can't be read are fetched again, not left for days", async (t) => {
  const config = folder(t);
  mkdirSync(join(config, 'Lists'), { mode: 0o700 });
  writeFileSync(join(config, 'Lists/latest'), `EasyList ${NEWER}, EasyPrivacy ${NEWER}\nnot lists`);
  writeFileSync(join(config, 'Lists/looked'), '');
  const from = await source(t, { 'easylist.txt': list('EasyList'), 'easyprivacy.txt': list('EasyPrivacy') });
  const { said, loads } = await start(t, config, [from.flag]);
  await said(`ad lists updated: EasyList ${NEWER}`);
  assert.equal(await loads(), false);
});
