import { execFileSync } from 'node:child_process';

/** Everything Morph's processes hold, in MB, as macOS counts it. */
export function memory(pid) {
  const all = execFileSync('ps', ['-axo', 'pid=,ppid='], { encoding: 'utf8' }).trim().split('\n').map((l) => l.trim().split(/\s+/).map(Number));
  const mine = [pid];
  for (let i = 0; i < mine.length; i++) mine.push(...all.filter(([, pp]) => pp === mine[i]).map(([p]) => p));
  let mb = 0;
  for (const p of mine) {
    try {
      const said = execFileSync('footprint', ['-p', String(p)], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] });
      const m = said.match(/Footprint: ([\d.]+) (KB|MB|GB)/);
      mb += m ? Number(m[1]) * { KB: 1 / 1024, MB: 1, GB: 1024 }[m[2]] : 0;
    } catch {} // it ended meanwhile
  }
  return { mb: Math.round(mb), processes: mine.length };
}
