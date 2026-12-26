// MORPH_BIN=... node lab/cancel/save.js FOLDER [answers.json]: opens each page once and saves its list. Only reads.
import { readFileSync, writeFileSync } from 'node:fs';
import { launchMorph } from '../../tests/lib/harness.js';
import { collect, worldOf } from './collect.js';
const [, , dir, answers = 'answers.json'] = process.argv;
const morph = await launchMorph({ loopback: true, extraArgs: ['--mute-audio'] });
try {
  const page = (await morph.connectPlaywright()).contexts()[0].pages()[0];
  await page.setViewportSize({ width: 1280, height: 780 });
  for (const [name, { url }] of Object.entries(JSON.parse(readFileSync(`${import.meta.dirname}/${answers}`, 'utf8')))) {
    try {
      const r = await page.goto(url, { waitUntil: 'domcontentloaded', timeout: 45000 });
      await new Promise((r) => setTimeout(r, 5000));
      const got = await (await worldOf(page))(collect);
      writeFileSync(`${dir}/${name}.json`, JSON.stringify(got)); console.log(name, r?.status(), got.all.length, got.url);
    } catch (e) { console.log(name, String(e).slice(0, 150)); }
  }
} finally { await morph.close(); }
