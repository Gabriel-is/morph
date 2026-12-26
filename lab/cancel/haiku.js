// [OUT=name] node lab/cancel/haiku.js FOLDER [answers.json]: Claude Haiku on every saved page, one call each.
import { readFileSync, writeFileSync } from 'node:fs';
import { ask } from './ask.js';
const [, , dir, answers = 'answers.json'] = process.argv, out = {}, uses = [];
for (const page of Object.keys(JSON.parse(readFileSync(`${import.meta.dirname}/${answers}`, 'utf8')))) {
  const { picked, use } = ask(JSON.parse(readFileSync(`${dir}/${page}.json`, 'utf8')));
  out[page] = picked; uses.push({ page, ...use });
}
writeFileSync(`${dir}/${process.env.OUT ?? 'haiku'}.out`, JSON.stringify(out)); console.table(uses);
