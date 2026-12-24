// Daily driver D4: last time's tabs come back, after a quit and after a crash.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { launchMorph, morphBinary, serveFixtures } from '../lib/harness.js';

const WINDOW = ['--headed', '--test-only-background', '--test-only-approval=allow'];
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

async function setup(t) {
  const site = await serveFixtures();
  t.after(() => site.close());
  const profileDir = mkdtempSync(join(tmpdir(), 'morph-tabs-'));
  // Not t.after: that would run before Morph is closed, which then writes it again.
  process.on('exit', () => rmSync(profileDir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }));
  const file = join(profileDir, 'morph-tabs.json');
  const launch = async (url = 'about:blank', extraArgs = []) => {
    const morph = await launchMorph({ url, profileDir, loopback: true, extraArgs: [...WINDOW, ...extraArgs] });
    t.after(() => morph.close());
    const browser = await morph.connectPlaywright();
    const cdp = await browser.newBrowserCDPSession();
    const targets = async () => (await cdp.send('Target.getTargets')).targetInfos.filter((i) => i.type === 'page');
    const tabs = async () => (await targets()).map((i) => i.url).sort();
    /** Wait until exactly these pages are open. */
    const showing = async (...pages) => {
      const want = pages.map((p) => (p.includes(':') ? p : site.url(p))).sort();
      let now;
      for (let i = 0; i < 100; i++) {
        now = await tabs();
        if (JSON.stringify(now) === JSON.stringify(want)) return;
        await wait(100);
      }
      assert.deepEqual(now, want);
    };
    const open = (page) => cdp.send('Target.createTarget', { url: page.includes(':') ? page : site.url(page) });
    const closeTab = async (page) => cdp.send('Target.closeTarget', { targetId: (await targets()).find((i) => i.url === site.url(page)).targetId });
    return { morph, browser, cdp, showing, open, closeTab };
  };
  /** Wait until the saved list is exactly these pages, in this order. */
  const saved = async (...pages) => {
    let now;
    for (let i = 0; i < 100; i++) {
      now = existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : null;
      if (JSON.stringify(now) === JSON.stringify(pages.map((p) => site.url(p)))) return;
      await wait(100);
    }
    assert.deepEqual(now, pages.map((p) => site.url(p)));
  };
  return { site, profileDir, file, launch, saved };
}

test('tabs come back after a quit, in order, without the one that was closed', async (t) => {
  const { site, file, launch, saved } = await setup(t);
  const first = await launch(site.url('hello.html'));
  await first.open('second.html');
  await first.open('article.html');
  await first.open('form.html');
  await first.open('chrome://version/');
  await first.showing('hello.html', 'second.html', 'article.html', 'form.html', 'chrome://version/');
  await first.closeTab('article.html');
  await first.showing('hello.html', 'second.html', 'form.html', 'chrome://version/');
  await first.morph.close(); // at once: quitting saves
  await saved('hello.html', 'second.html', 'form.html');
  assert.equal(statSync(file).mode & 0o777, 0o600);

  const second = await launch();
  await second.showing('hello.html', 'second.html', 'form.html'); // and no empty tab
  await saved('hello.html', 'second.html', 'form.html');
  await second.morph.close();

  // Asked for a page that's also on the list: one tab, not two.
  const third = await launch(site.url('second.html'));
  await wait(1000);
  await third.showing('second.html', 'hello.html', 'form.html');
});

test('tabs come back after a crash, next to a page Morph was asked to open', async (t) => {
  const { site, launch, saved } = await setup(t);
  const first = await launch(site.url('hello.html'));
  await first.open('second.html');
  await saved('hello.html', 'second.html');
  first.morph.proc.kill('SIGKILL');
  await first.morph.close();

  const second = await launch(site.url('article.html'));
  await second.showing('article.html', 'hello.html', 'second.html');
});

test('quitting while tabs are still coming back loses none', async (t) => {
  const { site, profileDir, file, launch } = await setup(t);
  const pages = Array.from({ length: 12 }, (_, i) => site.url(`hello.html?n=${i}`));
  writeFileSync(file, JSON.stringify(pages));
  const morph = await launch();
  await morph.morph.close();
  assert.deepEqual(JSON.parse(readFileSync(file, 'utf8')).sort(), [...pages].sort());
  assert.ok(!existsSync(join(profileDir, 'morph-tabs-restoring')), 'a normal quit is not a crash');
});

test('a page that never answers stays on the list, through a crash and a quit', async (t) => {
  const { site, profileDir, file } = await setup(t);
  // Without Playwright, which can't connect while a page hasn't answered.
  const launch = async (...extraArgs) => {
    const morph = await launchMorph({ profileDir, extraArgs: [...WINDOW, ...extraArgs] });
    t.after(() => morph.close());
    return morph;
  };
  const never = createServer(() => {});
  await new Promise((r) => never.listen(0, '127.0.0.1', r));
  t.after(() => { never.closeAllConnections(); never.close(); });
  const pages = [site.url('hello.html'), `http://127.0.0.1:${never.address().port}/slow`, site.url('second.html')];
  writeFileSync(file, JSON.stringify(pages));
  const listed = () => JSON.parse(readFileSync(file, 'utf8')).sort();
  const first = await launch();
  await wait(7000); // longer than a restore takes to settle
  assert.deepEqual(listed(), [...pages].sort());
  first.proc.kill('SIGKILL');
  await first.close();
  assert.deepEqual(listed(), [...pages].sort());
  const second = await launch('--test-only-keep-answer=keep');
  await wait(3000);
  await second.close();
  assert.deepEqual(listed(), [...pages].sort());
});

test('tabs opened by a page and in another window are kept, private ones are not', async (t) => {
  const { site, launch, saved } = await setup(t);
  const { morph, browser, cdp } = await launch(site.url('hello.html'));
  const page = browser.contexts()[0].pages()[0];
  await page.evaluate((url) => {
    const a = Object.assign(document.createElement('a'), { href: url, target: '_blank', textContent: 'open' });
    document.body.append(a);
    a.click();
  }, site.url('second.html'));
  await saved('hello.html', 'second.html');
  await cdp.send('Target.createTarget', { url: site.url('article.html'), newWindow: true });
  await saved('hello.html', 'second.html', 'article.html');
  const { browserContextId } = await cdp.send('Target.createBrowserContext');
  await cdp.send('Target.createTarget', { url: site.url('form.html'), browserContextId, newWindow: true });
  await wait(3500);
  await saved('hello.html', 'second.html', 'article.html');
  await morph.close();
  await saved('hello.html', 'second.html', 'article.html');
});

test('--no-restore starts empty and leaves the tabs for next time', async (t) => {
  const { site, file, launch } = await setup(t);
  const before = JSON.stringify([site.url('hello.html')]);
  writeFileSync(file, before);
  const morph = await launch('about:blank', ['--no-restore']);
  await morph.open('second.html');
  await wait(3500);
  await morph.showing('about:blank', 'second.html');
  await morph.morph.close();
  assert.equal(readFileSync(file, 'utf8'), before);
});

test('after a crash during the restore, Morph asks instead of trying again', async (t) => {
  const { site, profileDir, file, launch, saved } = await setup(t);
  const marker = join(profileDir, 'morph-tabs-restoring');
  writeFileSync(file, JSON.stringify([site.url('hello.html')]));
  writeFileSync(marker, '');

  // Not answered: nothing opens, and the tabs stay on the list with the new ones.
  const unanswered = await launch();
  await unanswered.open('second.html');
  await saved('second.html', 'hello.html');
  await unanswered.showing('about:blank', 'second.html');
  assert.match(unanswered.morph.log(), /asking before trying again/);
  await unanswered.morph.close();
  await saved('second.html', 'hello.html');
  assert.ok(existsSync(marker), 'so it asks again');

  const yes = await launch('about:blank', ['--test-only-keep-answer=keep']);
  await yes.showing('second.html', 'hello.html');
  await yes.morph.close();
  assert.ok(!existsSync(marker));

  writeFileSync(marker, '');
  const no = await launch(site.url('article.html'), ['--test-only-keep-answer=not-now']);
  await saved('article.html');
  await no.showing('article.html');
  assert.ok(!existsSync(marker));
  await no.morph.close();

  // The only saved page was asked for anyway: nothing left to ask about.
  writeFileSync(marker, '');
  const same = await launch(site.url('article.html'));
  await same.showing('article.html');
  assert.ok(!existsSync(marker));
  assert.doesNotMatch(same.morph.log(), /asking before/);
});

test('nothing lands in a private window, and one left open costs no tabs', async (t) => {
  const { site, profileDir, launch, saved } = await setup(t);
  const { morph, cdp, closeTab } = await launch(site.url('hello.html'));
  await saved('hello.html');
  const { browserContextId } = await cdp.send('Target.createBrowserContext');
  await cdp.send('Target.createTarget', { url: site.url('form.html'), browserContextId, newWindow: true });
  await wait(1000);
  const again = async (page) => {
    // What a clicked link does: it goes to the Morph that's running.
    const p = spawn(morphBinary(), ['--insecure-mock-keychain', ...WINDOW, `--profile-dir=${profileDir}`, `--url=${site.url(page)}`], { stdio: 'ignore' });
    assert.equal(await new Promise((r) => p.on('exit', r)), 0);
    for (let i = 0; i < 100; i++) {
      const found = (await cdp.send('Target.getTargets')).targetInfos.find((x) => x.url === site.url(page));
      if (found) return found;
      await wait(100);
    }
    assert.fail(`${page} never opened`);
  };
  assert.notEqual((await again('second.html')).browserContextId, browserContextId, 'the private window was newest');
  await saved('hello.html', 'second.html');
  await closeTab('hello.html');
  await saved('second.html');
  await closeTab('second.html');
  await wait(2500);
  assert.notEqual((await again('article.html')).browserContextId, browserContextId, 'only the private window was open');
  await saved('article.html');
  await closeTab('article.html');
  await wait(2500);
  await morph.close();
  await saved('article.html');
});
