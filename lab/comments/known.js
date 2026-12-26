// node lab/comments/known.js [fresh]: how often is the sorting right, where the answer is known?
import { readFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
const known = JSON.parse(readFileSync(`${import.meta.dirname}/${process.argv[2] ?? "known"}.json`, 'utf8'));
const out = execFileSync(`${import.meta.dirname}/sort`, { input: known.map(([, text], i) => JSON.stringify({ id: String(i), text })).join('\n') + '\n', encoding: 'utf8' });
const got = out.trim().split('\n').map(JSON.parse);
const table = {};
for (const a of got) {
  const [want, text] = known[a.id];
  ((table[want] ??= {})[a.kind] ??= 0, table[want][a.kind]++);
  if (a.kind !== want) console.log(`${want} -> ${a.kind}: ${a.english ?? text}`);
}
console.table(table);
const mid = (k) => got.map((a) => a[k]).filter(Boolean).sort((x, y) => x - y);
console.log('sorting, ms: middle', mid('ms')[got.length >> 1], 'slowest', mid('ms').at(-1), '| translating, ms:', mid('translateMs'));
