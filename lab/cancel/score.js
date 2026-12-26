// node lab/cancel/score.js FOLDER [answers.json]: how well each way finds what I found by hand.
// FOLDER has one NAME.json per page, from run.js save FOLDER.
import { readFileSync, existsSync } from 'node:fs';
import { KINDS, byRules, together } from './find.js';
const dir = process.argv[2], answers = JSON.parse(readFileSync(`${import.meta.dirname}/${process.argv[3] ?? 'answers.json'}`, 'utf8'));
const same = (a, b) => a.toLowerCase().replace(/[?.]$/, '').trim() === b.toLowerCase().replace(/[?.]$/, '').trim();
export function score(name, pick) {
  const total = {}, notes = [];
  for (const [page, a] of Object.entries(answers)) {
    const { all } = JSON.parse(readFileSync(`${dir}/${page}.json`, 'utf8'));
    const got = pick(page, all);
    if (!got) continue;
    for (const k of KINDS) {
      const t = total[k] ??= { must: 0, found: 0, shown: 0, right: 0 };
      const must = a[k].must ?? [], good = [...must.flat(), ...(a[k].ok ?? [])];
      const texts = (got[k] ?? []).map((id) => all.find((c) => c.id === id)?.text ?? '?');
      for (const m of must) { t.must++; if (texts.some((x) => m.some((y) => same(x, y)))) t.found++; else notes.push(`${page} ${k}: missed ${m[0]}`); }
      t.shown += texts.length;
      for (const x of texts) if (good.some((y) => same(x, y))) t.right++; else notes.push(`${page} ${k}: wrong "${x.slice(0, 60)}"`);
    }
  }
  console.log(`\n${name}`); console.table(total); console.log(notes.join('\n'));
}
for (const [page, a] of Object.entries(answers)) { const { all } = JSON.parse(readFileSync(`${dir}/${page}.json`, 'utf8')); for (const k of KINDS) for (const t of [...(a[k].must ?? []).flat(), ...(a[k].ok ?? [])]) if (!all.some((c) => same(c.text, t))) console.log('not on the page:', page, k, t); }
score('rules', (_, all) => byRules(all));
for (const m of ['mac', 'haiku', 'haiku2', 'haiku3']) if (existsSync(`${dir}/${m}.out`)) { const got = JSON.parse(readFileSync(`${dir}/${m}.out`, 'utf8')); score(m, (p) => got[p]); score(`rules + ${m}`, (p, all) => together(all, got[p])); }
