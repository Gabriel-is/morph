// A new tab opens Morph's own page, not Google's, and nothing is fetched for
// it (crates/bundle/src/newtab.rs).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { launchMorph } from '../lib/harness.js';
import { client } from '../lib/client.js';

test("a new tab is Morph's own page", { skip: process.platform !== 'darwin' }, async (t) => {
  const morph = await launchMorph({ extraArgs: ['--headed', '--test-only-background', '--test-only-approval=allow'] });
  t.after(() => morph.close());
  const { send, events, attached } = await client(t, morph);
  await send('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: false, flatten: true });
  for (let i = 0; i < 50 && !attached().length; i++) await new Promise((r) => setTimeout(r, 100));
  const { sessionId } = attached()[0];
  await send('Network.enable', {}, sessionId);
  const value = async (expression) => (await send('Runtime.evaluate', { expression, returnByValue: true }, sessionId)).result.result?.value;
  // The one a new tab gets, then the one for a search engine other than Google.
  for (const url of ['chrome://newtab/', 'chrome://new-tab-page/', 'chrome://new-tab-page-third-party/']) {
    await send('Page.navigate', { url }, sessionId);
    for (let i = 0; i < 50 && !(await value("!!document.querySelector('meta[name=morph-new-tab]') && document.readyState === 'complete'").catch(() => false)); i++) await new Promise((r) => setTimeout(r, 100));
    assert.equal(await value("document.querySelector('meta[name=morph-new-tab]') && document.body.innerText.trim()"), 'Morph', url);
    assert.equal(await value('document.title'), 'New Tab', url);
    assert.equal(await value('getComputedStyle(document.body).display'), 'flex', `${url} has its looks`);
  }
  await new Promise((r) => setTimeout(r, 1000));
  const asked = events.filter((e) => e.method === 'Network.requestWillBeSent').map((e) => e.params.request.url);
  assert.ok(asked.length >= 3, 'positive control: requests are seen');
  assert.deepEqual(asked.filter((u) => !u.startsWith('chrome://')), []);
});
