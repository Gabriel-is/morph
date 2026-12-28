// Daily driver D1: a window a person opens keeps its profile; agents' and
// off-screen runs stay temporary. Opening Morph again hands the page over.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { chmodSync, existsSync, mkdtempSync, readFileSync, realpathSync, rmSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { launchMorph, morphBinary, RUNTIME_DIR, serveFixtures } from '../lib/harness.js';

const HEADED = ['--headed', '--test-only-background', '--test-only-approval=allow'];

function tempDir(t, name) {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), name)));
  // Not t.after: that would run before Morph is closed, which then writes it again.
  process.on('exit', () => rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }));
  return dir;
}
const profileOf = (morph) => JSON.parse(readFileSync(join(RUNTIME_DIR, `${morph.proc.pid}.json`), 'utf8')).profile;

/** Launch the way a person does: a window, no --profile-dir, no lifeline. */
async function open(t, config, url, extraArgs = []) {
  const morph = await launchMorph({ url, ownProfile: true, lifeline: false, loopback: true, extraArgs: [...HEADED, ...extraArgs], env: { MORPH_CONFIG_DIR: config } });
  t.after(() => morph.close());
  return morph;
}

async function pageAt(browser, url) {
  for (let i = 0; i < 100; i++) {
    const page = browser.contexts().flatMap((c) => c.pages()).find((p) => p.url() === url);
    if (page) return page;
    await new Promise((r) => setTimeout(r, 100));
  }
  assert.fail(`no tab at ${url}: ${browser.contexts().flatMap((c) => c.pages()).map((p) => p.url())}`);
}

/** Wait for a tab at `url`. Asks Morph itself: Playwright doesn't notice tabs
 * opened after it connected. */
async function tabAt(cdp, url) {
  let urls;
  for (let i = 0; i < 100; i++) {
    urls = (await cdp.send('Target.getTargets')).targetInfos.filter((i) => i.type === 'page').map((i) => i.url);
    if (urls.includes(url)) return urls;
    await new Promise((r) => setTimeout(r, 100));
  }
  assert.fail(`no tab at ${url}: ${urls}`);
}

/** Run morph to its end; for launches that should exit by themselves. */
function run(args, env = {}) {
  return new Promise((resolve) => {
    const p = spawn(morphBinary(), ['--insecure-mock-keychain', ...args], { env: { ...process.env, ...env }, stdio: ['ignore', 'pipe', 'pipe'] });
    let log = '';
    p.stdout.on('data', (d) => (log += d));
    p.stderr.on('data', (d) => (log += d));
    const t = setTimeout(() => p.kill('SIGKILL'), 20000);
    p.on('exit', (code) => { clearTimeout(t); resolve({ code, log }); });
  });
}

test('a window keeps its profile: a cookie is still there after quitting', async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const config = tempDir(t, 'morph-daily-');
  const url = site.url('hello.html');

  const first = await open(t, config, url);
  assert.equal(profileOf(first), join(config, 'Profile'));
  assert.equal(statSync(join(config, 'Profile')).mode & 0o777, 0o700);
  let browser = await first.connectPlaywright();
  await (await pageAt(browser, url)).evaluate(() => { document.cookie = 'stay=yes; max-age=86400'; });
  await browser.close();
  assert.equal((await first.close()).code, 0);

  const second = await open(t, config, url);
  browser = await second.connectPlaywright();
  assert.match(await (await pageAt(browser, url)).evaluate(() => document.cookie), /stay=yes/);
  await browser.close();
});

test('a window started by a program, or with --temp-profile, gets a temporary profile', async (t) => {
  const config = tempDir(t, 'morph-daily-');
  for (const opts of [{ lifeline: true }, { lifeline: false, extra: ['--temp-profile'] }]) {
    const morph = await launchMorph({ ownProfile: true, lifeline: opts.lifeline, extraArgs: [...HEADED, ...(opts.extra ?? [])], env: { MORPH_CONFIG_DIR: config } });
    t.after(() => morph.close());
    const profile = profileOf(morph);
    assert.match(profile, /morph-profile-/);
    await morph.close();
    assert.ok(!existsSync(profile), 'removed on exit');
  }
  assert.ok(!existsSync(join(config, 'Profile')));
});

test('an off-screen run never uses the kept profile', async (t) => {
  const config = tempDir(t, 'morph-daily-');
  const morph = await launchMorph({ ownProfile: true, lifeline: false, env: { MORPH_CONFIG_DIR: config } });
  t.after(() => morph.close());
  assert.match(profileOf(morph), /morph-profile-/);
  assert.ok(!existsSync(join(config, 'Profile')));
});

test('a profile folder other people can open is refused', async (t) => {
  const dir = tempDir(t, 'morph-daily-');
  chmodSync(dir, 0o755);
  const { code, log } = await run([`--profile-dir=${dir}`]);
  assert.equal(code, 2, log);
  assert.match(log, /other users/);
  assert.match(log, /chmod 700/);
});

test('opening Morph again opens the page in the Morph that is running', async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const config = tempDir(t, 'morph-daily-');
  const morph = await open(t, config, site.url('hello.html'));
  const browser = await morph.connectPlaywright();
  t.after(() => browser.close());
  const cdp = await browser.newBrowserCDPSession();
  await tabAt(cdp, site.url('hello.html'));

  const again = await run([...HEADED, `--url=${site.url('second.html')}`], { MORPH_CONFIG_DIR: config });
  assert.equal(again.code, 0, again.log);
  assert.match(again.log, /already running/);
  const tabs = await tabAt(cdp, site.url('second.html'));
  assert.ok(tabs.includes(site.url('hello.html')), 'the first tab is untouched');

  const bare = await run(HEADED, { MORPH_CONFIG_DIR: config });
  assert.equal(bare.code, 0, bare.log);
  await new Promise((r) => setTimeout(r, 1000));
  assert.equal((await tabAt(cdp, site.url('hello.html'))).length, 2, 'no page given: no extra tab');
});

test('several pages opened at once each get a tab', async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const config = tempDir(t, 'morph-daily-');
  // An empty window: the first page uses its tab, the others must not.
  const morph = await open(t, config, 'about:blank');
  const browser = await morph.connectPlaywright();
  t.after(() => browser.close());
  const cdp = await browser.newBrowserCDPSession();
  const urls = ['hello.html', 'second.html', 'article.html', 'form.html'].map((p) => site.url(p));
  const runs = await Promise.all(urls.map((u) => run([...HEADED, `--url=${u}`], { MORPH_CONFIG_DIR: config })));
  for (const r of runs) assert.equal(r.code, 0, r.log);
  for (const u of urls) await tabAt(cdp, u);
  // A tab's address can be empty for a moment while its page arrives.
  let now;
  for (let i = 0; i < 50; i++) {
    now = (await tabAt(cdp, urls[0])).sort();
    if (now.length === urls.length && !now.includes('')) break;
    await new Promise((r) => setTimeout(r, 100));
  }
  assert.deepEqual(now, [...urls].sort(), 'no page lost, no empty tab left');
});
