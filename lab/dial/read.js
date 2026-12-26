// MORPH_BIN=... node lab/dial/read.js READ FOLDER [pages-second.json]: opens each page once, does both ways, saves them in FOLDER.
import { readFileSync, writeFileSync } from 'node:fs';
import { launchMorph } from '../../tests/lib/harness.js';
import { worldOf } from './world.js';
import { paragraphs } from './page.js';
import { choose, count, haiku, mac } from './dial.js';
const [, , read, dir] = process.argv, pages = JSON.parse(readFileSync(`${import.meta.dirname}/${process.argv[4] ?? 'pages.json'}`, 'utf8')), table = [];
const morph = await launchMorph({ loopback: true, extraArgs: ['--mute-audio'] });
try {
  const page = (await morph.connectPlaywright()).contexts()[0].pages()[0];
  await page.setViewportSize({ width: 1280, height: 780 });
  for (const [name, url] of Object.entries(pages)) {
    const r = await page.goto(url, { waitUntil: 'domcontentloaded', timeout: 45000 });
    await new Promise((r) => setTimeout(r, 3000));
    // At most about 1,200 words a page, from the top.
    let n = 0;
    const all = (await (await worldOf(page))(paragraphs)).filter((p) => (n += count(p.text)) <= 1200);
    writeFileSync(`${dir}/${name}.json`, JSON.stringify(all)); console.log(name, r?.status(), all.length, 'paragraphs', await page.title());
    if (!all.length) continue;
    for (const [how, f] of Object.entries({ mac: () => mac(all, read), haiku: () => haiku(all, read) })) {
      const got = await f(); writeFileSync(`${dir}/${name}.${how}.json`, JSON.stringify(got));
      const most = (l) => `${(choose(all, got.words, 1, l).share * 100).toFixed(0)}%`;
      table.push({ page: name, how, words: choose(all, [], 0).total, kept: got.words.length, asked: got.use.asked, 'most, level 2': most(2), 'level 3': most(3), 'any level': most(5), s: +(got.use.ms / 1000).toFixed(1), cost: +got.use.cost.toFixed(4) });
    }
  }
} finally { await morph.close(); console.table(table); }
