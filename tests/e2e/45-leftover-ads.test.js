// Sponsored results on YouTube and Amazon, and the room CNN keeps for an ad
// (LEFT in crates/shell/src/hide.rs, and the bundled lists). The pages are the
// bones of the real ones, answered at the real addresses with no network.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { launchMorph } from '../lib/harness.js';
import { client } from '../lib/client.js';

const PAGES = {
  amazon: 'https://www.amazon.com/s?k=headphones',
  youtube: 'https://www.youtube.com/results?search_query=shoes',
  cnn: 'https://www.cnn.com/',
};

async function start(t, extraArgs = []) {
  const morph = await launchMorph({ extraArgs });
  t.after(() => morph.close());
  const { send, events, attached } = await client(t, morph);
  await send('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: false, flatten: true });
  for (let i = 0; i < 50 && !attached().length; i++) await new Promise((r) => setTimeout(r, 100));
  const { sessionId } = attached()[0];
  await send('Fetch.enable', {}, sessionId);
  let answered = 0;
  /** Show the page, and say how high its ads and its own things are. */
  return async (name) => {
    const going = send('Page.navigate', { url: PAGES[name] }, sessionId);
    const body = readFileSync(new URL(`../fixtures/leftovers/${name}.html`, import.meta.url)).toString('base64');
    let done = false;
    going.finally(() => { done = true; });
    while (!done) {
      const paused = events.filter((e) => e.method === 'Fetch.requestPaused').slice(answered);
      answered += paused.length;
      for (const { params: { requestId, request } } of paused) {
        await send('Fetch.fulfillRequest', { requestId, ...(request.url === PAGES[name] ? { responseCode: 200, body } : { responseCode: 404 }) }, sessionId);
      }
      await new Promise((r) => setTimeout(r, 20));
    }
    await new Promise((r) => setTimeout(r, 1500));
    const expression = `(() => {
      const heights = (s) => [...document.querySelectorAll(s)].map((e) => e.getBoundingClientRect().height);
      return { url: location.href, ads: heights('[data-ad]'), own: heights('[data-keep]'), main: document.querySelector('main')?.getBoundingClientRect().top };
    })()`;
    const { result } = (await send('Runtime.evaluate', { expression, returnByValue: true }, sessionId)).result;
    assert.equal(result.value.url, PAGES[name]);
    return result.value;
  };
}

test('sponsored results and the room for ads are gone, and nothing else is', async (t) => {
  const show = await start(t);
  for (const name of Object.keys(PAGES)) {
    const { ads, own, main } = await show(name);
    assert.ok(ads.length && ads.every((h) => h === 0), `${name} still shows an ad: ${ads}`);
    assert.ok(own.length && own.every((h) => h > 0), `${name} lost something of its own: ${own}`);
    if (name === 'cnn') assert.equal(main, 40, 'the page starts right under the menu');
  }
});

test('with a list that names none of them, YouTube\'s show', async (t) => {
  const show = await start(t, [`--adblock-lists=${new URL('../fixtures/filters-none', import.meta.url).pathname}`]);
  const { ads } = await show('youtube');
  assert.ok(ads.every((h) => h > 0), `the page would show them: ${ads}`);
});
