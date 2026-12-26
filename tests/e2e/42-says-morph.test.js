// Built-in pages and menus call the browser Morph; Chromium keeps its credit,
// and sites are told what they always were (crates/bundle/src/names.rs).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { launchMorph, serveFixtures } from '../lib/harness.js';
import { client } from '../lib/client.js';

test('built-in pages say Morph, not Chromium', { skip: process.platform !== 'darwin' }, async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('hello.html'), extraArgs: ['--headed', '--test-only-background', '--test-only-approval=allow'] });
  t.after(() => morph.close());
  const { send, attached } = await client(t, morph);
  await send('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: false, flatten: true });
  for (let i = 0; i < 50 && !attached().length; i++) await new Promise((r) => setTimeout(r, 100));
  const { sessionId } = attached()[0];
  const value = async (expression) => (await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true }, sessionId)).result.result?.value;
  // Every text on the page, web components included.
  const text = `(() => { const all = (n) => [...n.childNodes].map((c) => c.nodeType === 3 ? c.data : ['STYLE', 'SCRIPT'].includes(c.nodeName) ? '' : all(c.shadowRoot ?? c) + (c.shadowRoot ? all(c) : '')).join(' '); return document.title + ' ' + all(document); })()`;
  const page = async (url, has) => {
    await send('Page.navigate', { url }, sessionId);
    let seen;
    for (let i = 0; i < 100 && !has.test(seen ?? ''); i++) {
      await new Promise((r) => setTimeout(r, 100));
      seen = await value(text).catch(() => '');
    }
    assert.match(seen, has, url);
    return seen;
  };
  const about = await page('chrome://settings/help', /About Morph/);
  assert.match(about, /The Chromium Authors/);
  assert.match(about, /Morph is made possible by the/);
  assert.doesNotMatch(about.replace(/The Chromium Authors|made possible by the\s+Chromium\s+open source/g, ''), /Chromium/);
  assert.doesNotMatch(await page('chrome://settings/privacy', /Privacy and security/), /Chromium/);

  await page(site.url('hello.html'), /./);
  assert.doesNotMatch(await value('navigator.userAgent + JSON.stringify(navigator.userAgentData)'), /Morph/);
});
