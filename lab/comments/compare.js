// node lab/comments/compare.js FILE: real comments (from DUMP=FILE run.js real …), sorted
// on this Mac and by Claude Haiku. Prints what either would hide, to judge by hand.
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
const all = readFileSync(`${process.argv[2]}`, 'utf8').trim().split('\n').map(JSON.parse);
const system = readFileSync(`${import.meta.dirname}/haiku.js`, 'utf8').match(/const system = `([^`]*)`/)[1].replace('fine: everything else, including', 'fine: everything else, including heated arguments and strong opinions about politics, countries, wars, leaders or companies,');
const got = [], use = { in: 0, out: 0, cost: 0, ms: 0 };
for (let i = 0; i < all.length; i += 20) {
  const some = all.slice(i, i + 20);
  const r = JSON.parse(execFileSync('claude', ['-p', '--model', process.env.MODEL ?? 'haiku', '--tools', '', '--strict-mcp-config', '--setting-sources', '', '--no-session-persistence', '--output-format', 'json', '--system-prompt', system], { cwd: tmpdir(), input: some.map((c, n) => `${n}: ${JSON.stringify(c.text.slice(0, 4000))}`).join('\n'), encoding: 'utf8' }));
  use.cost += r.total_cost_usd; use.ms += r.duration_api_ms;
  for (const m of Object.values(r.modelUsage)) { use.in += m.inputTokens + m.cacheReadInputTokens + m.cacheCreationInputTokens; use.out += m.outputTokens; }
  let a = []; try { a = JSON.parse(r.result.slice(r.result.indexOf('['), r.result.lastIndexOf(']') + 1)); } catch { console.log('not JSON, batch', i); }
  for (const [n, kind, tr] of a) got.push({ id: i + n, kind, tr });
}
const out = execFileSync(`${import.meta.dirname}/sort`, { input: all.map((c, i) => JSON.stringify({ id: String(i), text: c.text })).join('\n') + '\n', encoding: 'utf8' });
const local = out.trim().split('\n').map(JSON.parse);
for (const a of got) if (a.kind !== 'fine' || local[a.id].kind !== 'fine') console.log(`${a.id} Claude ${a.kind}, mac ${local[a.id].kind}: ${(a.tr || all[a.id].text).replace(/\s+/g, ' ').slice(0, 260)}`);
console.log(got.length, 'of', all.length, use, 'per 1000 comments: $', (use.cost / all.length * 1000).toFixed(3));
