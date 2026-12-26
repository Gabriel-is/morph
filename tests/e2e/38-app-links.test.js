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
  const times = async (what, n) => {
    for (let i = 0; i < 50 && morph.log().split(what).length <= n; i++) await new Promise((r) => setTimeout(r, 100));
    assert.equal(morph.log().split(what).length - 1, n, `${what}:\n${morph.log()}`);
  };
  return { site, morph, page, said, stayed, count, times };
}

test('an email link opens the mail app; others ask; the page stays', async (t) => {
  const { page, said, stayed, count, times } = await start(t, [...WINDOW, '--test-only-app-link=open']);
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
  await times('opening a morphtest: link', 2);
  for (let i = 0; i < 50 && (await count()) > 1; i++) await new Promise((r) => setTimeout(r, 100));
  assert.equal(await count(), 1);
  await page.click('#app', { modifiers: ['ControlOrMeta'] });
  await times('opening a morphtest: link', 3);
  for (let i = 0; i < 50 && (await count()) > 1; i++) await new Promise((r) => setTimeout(r, 100));
  assert.equal(await count(), 1, 'nor a Cmd-clicked one');
  // A sign-in that ends by sending you to its app.
  await page.goto(`${new URL(page.url()).origin}/__redirect?to=morphtest://signed-in`).catch(() => {});
  await times('opening a morphtest: link', 4);
  await stayed();
});

test('one click opens one email, however many a page then tries', async (t) => {
  const { morph, page, said } = await start(t, [...WINDOW, '--test-only-app-link=stay']);
  await page.click('#many');
  await said('opening a mailto: link');
  await said('a mailto: link was not opened: you stayed on the page');
  await said('a mailto: link was not opened: you said no to this site');
  assert.equal(morph.log().split('opening a mailto: link').length - 1, 1);
});

test('after "Stay here", a page can only ask again when a link is clicked', async (t) => {
  const { page, said, times } = await start(t, [...WINDOW, '--test-only-app-link=stay']);
  await page.goto(`${page.url()}?auto`);
  await said('a morphtest: link was not opened: you stayed on the page');
  await new Promise((r) => setTimeout(r, 300)); // let the cancelled one end
  await page.reload();
  await said('a morphtest: link was not opened: you said no to this site');
  await page.goto(page.url().replace('?auto', '?frame'));
  await said('a morphtest: link was not opened: a frame tried it with no click');
  await new Promise((r) => setTimeout(r, 6500)); // the click it was may still count until then
  await page.click('#app');
  await times('you stayed on the page', 2);
});

test('the question names who started it, not whose page is showing', async (t) => {
  const { site, page, said, stayed } = await start(t, [...WINDOW, '--test-only-app-link=stay']);
  const [here, there] = [new URL(page.url()).host, new URL(site.other('')).host];
  // A frame from another site steers the page it's in: no email opens by itself.
  await page.goto(`${page.url()}?holds=${encodeURIComponent(site.other('applinks.html?steers'))}`);
  await page.frameLocator('iframe').locator('#steer').click();
  await said(`test: ${there} asks, on ${here}`);
  await said('a mailto: link was not opened: you stayed on the page');
  // A page steers another site's page in a window it opened.
  await page.goto(site.url('applinks.html'));
  const popped = page.waitForEvent('popup');
  await page.evaluate((u) => { window.w = window.open(u); }, site.other('applinks.html'));
  await (await popped).waitForSelector('#mail');
  await page.evaluate(() => { window.w.location = 'morphtest://steered'; });
  await said(`test: ${here} asks, on ${there}`);
  await page.fill('#note', 'half a letter');
  await stayed();
});

test('with two tabs of a site, the question is on the one that was Cmd-clicked', async (t) => {
  const { site, page, said, count, times } = await start(t, [...WINDOW, '--test-only-app-link=open']);
  const popped = page.waitForEvent('popup');
  await page.evaluate((u) => { window.open(u); }, site.url('applinks.html?second'));
  const second = await popped;
  await second.click('#app', { modifiers: ['ControlOrMeta'] });
  await said('opening a morphtest: link');
  await said(`at ${site.url('applinks.html?second')}`);
  for (let i = 0; i < 50 && (await count()) > 2; i++) await new Promise((r) => setTimeout(r, 100));
  assert.equal(await count(), 2);
  // The same for a web address that leads to the app.
  await second.click('#led', { modifiers: ['ControlOrMeta'] });
  await times(`at ${site.url('applinks.html?second')}`, 2);
  for (let i = 0; i < 50 && (await count()) > 2; i++) await new Promise((r) => setTimeout(r, 100));
  assert.equal(await count(), 2);
  // Two at once leave no empty tab behind either.
  await Promise.all([0, 1].map(() => second.click('#app', { modifiers: ['ControlOrMeta'] })));
  for (let i = 0; i < 50 && (await count()) !== 2; i++) await new Promise((r) => setTimeout(r, 100));
  await new Promise((r) => setTimeout(r, 1000));
  assert.equal(await count(), 2);
});

test('a link no app opens does nothing, and off-screen none of them do', async (t) => {
  for (const [args, says] of [[WINDOW, 'no app on this computer opens morphtest: links'], [[], 'a morphtest: link is for another app; nothing opened (no window)']]) {
    const { page, said, stayed } = await start(t, args);
    await page.click('#app');
    await said(says);
    await stayed();
  }
});
