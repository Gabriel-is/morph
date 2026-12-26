// node lab/cancel/mac.js PICK FOLDER [answers.json]: Apple's on-device model, one small question per shortlisted link.
import { readFileSync, writeFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { KINDS, MOST, lines, shortlist } from './find.js';
const [, , pick, dir, answers = 'answers.json'] = process.argv;
const ask = [], out = {};
for (const page of Object.keys(JSON.parse(readFileSync(`${import.meta.dirname}/${answers}`, 'utf8')))) {
  const { all } = JSON.parse(readFileSync(`${dir}/${page}.json`, 'utf8'));
  const line = new Map(lines(all).split('\n').map((l) => [+l.split(' | ')[0], l.replace(/^\d+ \| /, '')]));
  out[page] = Object.fromEntries(KINDS.map((k) => [k, []]));
  for (const kind of KINDS) for (const id of shortlist(all, kind)) ask.push({ page, kind, id, line: line.get(id) });
}
const got = execFileSync(pick, { input: ask.map((a) => JSON.stringify(a)).join('\n'), encoding: 'utf8' }).trim().split('\n').map((l) => JSON.parse(l));
const ms = {};
for (const a of got) { ms[a.page] = (ms[a.page] ?? 0) + a.ms; if (a.yes && out[a.page][a.kind].length < MOST) out[a.page][a.kind].push(a.id); }
writeFileSync(`${dir}/mac.out`, JSON.stringify(out)); console.log(`${got.length} questions; ms per page`, ms);
