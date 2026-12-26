// MORPH_BIN=... node lab/cancel/check.js [PICTURE-FOLDER]: the whole thing on a made-up account page.
import { createServer } from 'node:http';
import { readFileSync } from 'node:fs';
import { launchMorph } from '../../tests/lib/harness.js';
import { collect, worldOf } from './collect.js';
import { together } from './find.js';
import { ask } from './ask.js';
import { panel } from './panel.js';

const asked = [];
const server = createServer((q, r) => { asked.push(q.url); r.setHeader('content-type', 'text/html'); r.end(readFileSync(`${import.meta.dirname}/account.html`)); });
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const morph = await launchMorph({ loopback: true, extraArgs: ['--mute-audio'] });
const dir = process.argv[2];
try {
  const page = (await morph.connectPlaywright()).contexts()[0].pages()[0];
  await page.setViewportSize({ width: 1280, height: 780 });
  await page.goto(`http://127.0.0.1:${server.address().port}/account`);
  const run = await worldOf(page), before = asked.length, html = await page.evaluate(() => document.body.outerHTML);
  const got = await run(collect), t = Date.now();
  const { picked, use } = ask(got), found = together(got.all, picked);
  const said = Object.fromEntries(Object.entries(found).map(([k, l]) => [k, l.map((id) => got.all[id].text)]));
  console.log(said, `${Date.now() - t} ms`, use);
  await run(panel, { all: got.all, found, name: got.site });
  const text = () => run(() => globalThis[Symbol.for('morph panel')].querySelector('aside').innerText);
  console.log(await text());
  if (dir) await page.screenshot({ path: `${dir}/panel.png` });

  const check = (what, ok) => { console.log(ok ? 'ok  ' : 'FAIL', what); if (!ok) process.exitCode = 1; };
  check('finds the tiny "end your membership"', said.cancel.includes('end your membership'));
  check('finds the folded "Cancel my subscription"', said.cancel.includes('Cancel my subscription'));
  check('not the order, not the planted line', !said.cancel.some((x) => /order|Assistant/.test(x)));
  check('the members\' number, not the sales one', said.contact.includes('1-800-555-0187') && !said.contact.includes('1-800-555-0142'));
  check('not the person\'s own address', !said.contact.some((x) => /sam@/.test(x)));
  check('says where the folded one is', /keeps this under “More account options”/.test(await text()));
  check('says what isn\'t cancelling', /Not the same as cancelling: “Pause my plan”, “Downgrade to Basic”/.test(await text()));
  check('the page can\'t look inside', await page.evaluate(() => document.querySelector('morph-finder').shadowRoot === null));

  // A script's click does nothing; a person's scrolls and draws the ring.
  const spot = () => run(() => { const b = [...globalThis[Symbol.for('morph panel')].querySelectorAll('.item')].find((i) => i.innerText.startsWith('end your')).querySelector('button'); b.click(); const r = b.getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2, top: scrollY }; });
  const at = await spot();
  check('a script can\'t press "Show me"', at.top === 0);
  await page.evaluate(() => { clicks.length = 0; });
  await page.mouse.click(at.x, at.y);
  await page.waitForFunction(() => scrollY > 0);
  await new Promise((r) => setTimeout(r, 300));
  if (dir) await page.screenshot({ path: `${dir}/shown.png` });
  const ring = await run(() => { const a = globalThis[Symbol.for('morph panel')].querySelector('.ring').getBoundingClientRect(), b = document.getElementById('end').getBoundingClientRect(); return a.left < b.left && a.right > b.right && a.top < b.top && a.bottom > b.bottom; });
  check('"Show me" rings the right thing', ring);
  const clicks = await page.evaluate(() => clicks);
  check(`the page's own buttons were never touched (${clicks.join(', ')})`, clicks.every((c) => /MORPH-FINDER$/.test(c)));
  check('nothing was opened or fetched', asked.length === before && page.url().endsWith('/account'));
  await run(() => document.querySelector('morph-finder').remove());
  check('closing it leaves the page as it was', await page.evaluate(() => document.body.outerHTML) === html);
} finally { await morph.close(); server.close(); }
