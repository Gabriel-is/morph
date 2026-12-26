// The boxes blocked ads leave behind are hidden, as the ad lists say.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { join } from 'node:path';
import { FIXTURES, launchMorph, serveFixtures } from '../lib/harness.js';

const LISTS = join(FIXTURES, 'filters-hide');

async function start(t, { path = 'adboxes.html', other = false, extraArgs = [] } = {}) {
  const site = await serveFixtures();
  t.after(() => site.close());
  const url = other ? site.other(path) : site.url(path);
  const morph = await launchMorph({ url, loopback: true, extraArgs: [`--adblock-lists=${LISTS}`, ...extraArgs] });
  t.after(() => morph.close());
  const page = (await morph.connectPlaywright()).contexts()[0].pages()[0];
  await page.waitForSelector('.story');
  const shown = () => page.evaluate(() => [...document.querySelectorAll('body div')].filter((d) => d.offsetHeight && d.className !== 'wrap').map((d) => d.textContent));
  const settles = async (want) => {
    let got;
    for (let i = 0; i < 50; i++) {
      got = await shown();
      if (JSON.stringify(got) === JSON.stringify(want)) return;
      await new Promise((r) => setTimeout(r, 50));
    }
    assert.deepEqual(got, want);
  };
  return { site, page, settles };
}

const REST = ['kept on this site', 'for another site', 'the news'];

test('general and site rules hide boxes, exceptions keep them, in a window and off-screen', async (t) => {
  for (const extraArgs of [[], ['--headed', '--test-only-background', '--test-only-approval=allow']]) {
    const { site, page, settles } = await start(t, { extraArgs });
    await settles(REST);
    // The next page, and coming back.
    await page.goto(site.url('hello.html'));
    await page.evaluate(() => history.back()); // Playwright's goBack never hears a page Chromium kept whole
    await page.waitForURL(/adboxes/, { waitUntil: 'commit' });
    await settles(REST);
    assert.equal(await page.evaluate(() => document.adoptedStyleSheets.length), 1, 'no second set of rules');
    await page.reload();
    await settles(REST);
  }
});

test('a box that comes later is hidden, and a page can not drop the rules', async (t) => {
  const { page, settles } = await start(t);
  await settles(REST);
  await page.evaluate(() => { document.body.insertAdjacentHTML('beforeend', '<section><div class="late-ad">late</div><div class="fine">more news</div></section>'); });
  await settles([...REST, 'more news']);
  await page.evaluate(() => { document.adoptedStyleSheets = []; document.body.append(document.createElement('p')); });
  await settles([...REST, 'more news']);
});

test('a box named only later is hidden, and a form with awkward field names stops nothing', async (t) => {
  const { page, settles } = await start(t, { path: 'adboxes.html?form' });
  await page.evaluate(() => {
    document.body.insertAdjacentHTML('beforeend', '<form><input name="classList"><input name="id"><input name="getAttribute"><input name="querySelectorAll"><input name="nodeType"></form><section><div>named later</div></section>');
    document.querySelector('section div').className = 'late-ad';
  });
  await settles(REST);
});

test('the first page of a tab a link opens is covered too', async (t) => {
  const { site, page } = await start(t, { extraArgs: ['--headed', '--test-only-background', '--test-only-approval=allow'] });
  const context = page.context();
  const opened = context.waitForEvent('page');
  await page.evaluate((url) => { document.body.innerHTML = `<a href="${url}" target="_blank" style="position:fixed;inset:0">go</a>`; }, site.url('adboxes.html?2'));
  await page.click('a');
  const tab = await opened;
  await tab.waitForSelector('.story');
  await tab.waitForFunction(() => !document.querySelector('.house-ad').offsetHeight && !document.querySelector('.ad-box').offsetHeight, null, { timeout: 5000 });
});

test('a site the lists except from general rules keeps those boxes', async (t) => {
  const { settles } = await start(t, { other: true });
  const all = ['top', 'general, by class', 'general, inside', 'general, by attribute', 'kept on this site', 'for another site', 'the news'];
  await settles(all);
  await new Promise((r) => setTimeout(r, 500)); // general rules come a moment after the site's own
  await settles(all);
});
