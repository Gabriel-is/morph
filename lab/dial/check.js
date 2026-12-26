// MORPH_BIN=... node lab/dial/check.js READ [PICTURE-FOLDER]: the dial, highlights and pop-up on a made-up page.
import { readFileSync } from 'node:fs';
import { launchMorph } from '../../tests/lib/harness.js';
import { worldOf } from './world.js';
import { paragraphs, swap } from './page.js';
import { check, choose, haiku } from './dial.js';
const [, , read, dir] = process.argv;
const pick = [['the old man', 'старий чоловік'], ['to the river', 'до річки'], ['The water', 'Вода'], ['near the bridge', 'біля мосту'], ['a young girl', 'молода дівчина'], ['at the water', 'на воду'], ['fresh bread', 'свіжий хліб'], ['in a small bag', 'у маленькій сумці'], ['in the city', 'в місті'], ['often', 'часто'], ['in the evening', 'ввечері'],
  // Wrong on purpose: endings that don't fit the English, or each other.
  ['clean water', 'чиста вода'], ['the boats', 'човнами'], ['his dog', 'його великий собаку'], ['the dog', 'собака'], ['was lonely', 'було самотньо'], ['One day', 'One день'], ['The autumn', 'восени'],
  // Known miss: right only as "of his кохан", an old cloth.
  ['the old man’s love', 'його кохана']];
const ok = (what, yes) => { console.log(yes ? 'ok  ' : 'FAIL', what); if (!yes) process.exitCode = 1; };
const morph = await launchMorph({ loopback: true, extraArgs: ['--mute-audio'] });
try {
  const page = (await morph.connectPlaywright()).contexts()[0].pages()[0];
  await page.setViewportSize({ width: 1280, height: 780 });
  await page.setContent(readFileSync(`${import.meta.dirname}/story.html`, 'utf8'));
  const run = await worldOf(page), all = await run(paragraphs);
  ok('reads the story, not the menu', all.length === 3);
  const picks = pick.map(([en, uk]) => { const p = all.find((p) => p.text.includes(en)); const at = p.text.indexOf(en); return { id: p.id, en, uk, at, end: at + en.length }; });
  const words = await check(all, picks, read), said = words.map((w) => w.uk);
  console.log(said.join(' | '));
  ok('all seven planted mistakes are refused', !pick.slice(11, -1).some(([, uk]) => said.includes(uk)));
  ok('at least 9 of the 11 good ones are kept', pick.slice(0, 11).filter(([, uk]) => said.includes(uk)).length >= 9);
  const at = (n) => choose(all, words, n), key = (c) => c.words.map((w) => `${w.id}/${w.at}`);
  const steps = [0, 0.05, 0.1, 0.2, 0.3].map(at);
  console.log('share shown:', steps.map((s) => `${(s.share * 100).toFixed(0)}%`).join(', '));
  ok('never more than asked for', steps.every((s, i) => s.share <= [0, 0.05, 0.1, 0.2, 0.3][i]));
  ok('0% shows none', steps[0].words.length === 0);
  const html = await page.evaluate(() => document.body.innerHTML);
  await run(() => { const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT); const l = []; for (let n; (n = w.nextNode());) l.push(n); globalThis.was = l; });
  const shown = await run(swap, at(1).words);
  ok('every chosen word is on the page', shown === at(1).words.length && shown === await page.evaluate(() => document.querySelectorAll('morph-word').length));
  ok('a link stays a link', await page.evaluate(() => { document.getElementById('link').click(); return hits === 1 && document.getElementById('link').textContent === 'молода дівчина'; }));
  ok('a capital starts the sentence', await page.evaluate(() => document.body.innerText.includes('Вода was cold')));
  await page.hover('morph-word:has-text("маленькій")');
  const card = await run(() => globalThis[Symbol.for('morph dial')].said);
  console.log(card);
  ok('the pop-up explains it', /Here: “in a small bag”/.test(card) && /small/.test(card) && /bag/.test(card) && /маленькій is “in” or “on” form/.test(card));
  if (dir) await page.screenshot({ path: `${dir}/made-up.png` });
  await page.mouse.move(5, 5);
  ok('it goes when the pointer leaves', await page.evaluate(() => !document.querySelector('morph-card')));
  await run(swap, []);
  ok('back at 0% the page is exactly as it was', await page.evaluate(() => document.body.innerHTML) === html);
  ok('with the very same pieces of text', await run(() => { const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT); let i = 0; for (let n; (n = w.nextNode());) if (n !== globalThis.was[i++]) return false; return i === globalThis.was.length; }));
  if (dir) {
    await page.goto('https://www.gutenberg.org/files/902/902-h/902-h.htm', { waitUntil: 'domcontentloaded' });
    await new Promise((r) => setTimeout(r, 3000));
    const run = await worldOf(page), some = (await run(paragraphs)).slice(0, 18), got = await haiku(some, read);
    for (const n of [0.1, 0.3]) {
      const c = choose(some, got.words, n), t = Date.now(); await run(swap, c.words); console.log(`real page at ${n * 100}%: ${(c.share * 100).toFixed(1)}% shown, moved in ${Date.now() - t} ms`);
      // The paragraphs with the most to see, and the pop-up on one phrase in the middle.
      await page.evaluate(() => { const p = [...document.querySelectorAll('p')].slice(6).sort((a, b) => b.querySelectorAll('morph-word').length - a.querySelectorAll('morph-word').length)[0]; scrollTo(0, p.getBoundingClientRect().top + scrollY - 200); });
      await new Promise((r) => setTimeout(r, 500));
      const box = await page.evaluate(() => { const l = [...document.querySelectorAll('morph-word')].filter((e) => { const r = e.getBoundingClientRect(); return r.top > 150 && r.bottom < 560; }); const r = (l.find((e) => e.textContent.split(' ').length > 2) ?? l[0]).getClientRects()[0]; return { x: r.x + 8, y: r.y + 8 }; });
      await page.mouse.move(box.x, box.y); await new Promise((r) => setTimeout(r, 300));
      await page.screenshot({ path: `${dir}/story-${n * 100}.png` });
    }
  }
} finally { await morph.close(); }
