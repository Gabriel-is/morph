// A link for another app (mailto:, zoommtg:) leaves the page where it is.
// Before, it was replaced by an error page, and what was typed there was gone.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { launchMorph, serveFixtures } from '../lib/harness.js';

const WINDOW = ['--headed', '--test-only-background', '--test-only-approval=allow'];

async function start(t, extraArgs) {
  const site = await serveFixtures();
  t.after(() => site.close());
  const url = site.url('applinks.html');
  const morph = await launchMorph({ url, loopback: true, extraArgs });
  t.after(() => morph.close());
  const browser = await morph.connectPlaywright();
  const page = browser.contexts()[0].pages()[0];
  await page.waitForSelector('#mail');
  await page.fill('#note', 'half a letter');
  const said = async (what) => {
    for (let i = 0; i < 50; i++) {
      if (morph.log().includes(what)) return;
      await new Promise((r) => setTimeout(r, 100));
    }
    assert.fail(`never logged "${what}":\n${morph.log()}`);
  };
  const stayed = async () => {
    assert.equal(page.url(), url);
    assert.equal(await page.inputValue('#note'), 'half a letter');
  };
  const count = async () => {
    const cdp = await browser.newBrowserCDPSession();
    return (await cdp.send('Target.getTargets')).targetInfos.filter((i) => i.type === 'page').length;
  };
  return { morph, page, said, stayed, count };
}

test('an email link opens the mail app; others ask; the page stays', async (t) => {
  const { morph, page, said, stayed, count } = await start(t, [...WINDOW, '--test-only-app-link=open']);
  await page.click('#mail');
  await said('opening a mailto: link in Test App');
  await stayed();
  await page.click('#app');
  await said('opening a morphtest: link in Test App');
  await stayed();
  await page.click('#share');
  await said('a smb: link was not opened: that kind is never handed on');
  await stayed();
  // A tab made only for the link doesn't stay behind, empty.
  await page.click('#tab');
  for (let i = 0; i < 50 && (await count()) > 1; i++) await new Promise((r) => setTimeout(r, 100));
  assert.equal(await count(), 1);
  assert.equal(morph.log().split('opening a morphtest: link').length - 1, 2);
});

test('after "Stay here", a page can only ask again when a link is clicked', async (t) => {
  const { morph, page, said } = await start(t, [...WINDOW, '--test-only-app-link=stay']);
  await page.goto(`${page.url()}?auto`);
  await said('a morphtest: link was not opened: you stayed on the page');
  await page.reload();
  await said('a morphtest: link was not opened: you said no to this site');
  await page.goto(page.url().replace('?auto', '?frame'));
  await said('a morphtest: link was not opened: a frame tried it with no click');
  await page.click('#app');
  for (let i = 0; i < 50 && morph.log().split('you stayed on the page').length < 3; i++) await new Promise((r) => setTimeout(r, 100));
  assert.equal(morph.log().split('you stayed on the page').length - 1, 2);
});

test('a link no app opens does nothing, and off-screen none of them do', async (t) => {
  for (const [args, says] of [[WINDOW, 'no app on this computer opens morphtest: links'], [[], 'a morphtest: link is for another app; nothing opened (no window)']]) {
    const { page, said, stayed } = await start(t, args);
    await page.click('#app');
    await said(says);
    await stayed();
  }
});
