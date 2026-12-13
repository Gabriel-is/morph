// LAB: whole-browser memory (macOS `footprint` over the full process tree).
// node bench/memcmp.js   (uses MORPH_BIN for the morph runs)
import { spawn, execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { chromium } from 'playwright-core';
import { launchMorph } from '../lib/harness.js';
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const ONE = ['https://weather.com/'];
const FIVE = ['https://weather.com/', 'https://www.cnn.com/', 'https://en.wikipedia.org/wiki/Chromium_Embedded_Framework', 'https://www.dailymail.co.uk/home/index.html', 'https://www.speedtest.net/'];

function tree(pid) {
  const out = [pid];
  for (let i = 0; i < out.length; i++) {
    try { out.push(...execFileSync('pgrep', ['-P', String(out[i])]).toString().trim().split('\n').filter(Boolean).map(Number)); } catch {}
  }
  return out;
}
function footprintMB(pids) {
  const f = join(tmpdir(), `morph-fp-${process.pid}.json`);
  execFileSync('footprint', ['-j', f, ...pids.flatMap((p) => ['-p', String(p)])], { stdio: 'ignore' });
  const j = JSON.parse(readFileSync(f, 'utf8'));
  rmSync(f, { force: true });
  const total = j.total_footprint ?? (j.processes ?? []).reduce((s, p) => s + (p.footprint ?? 0), 0);
  return Math.round(total / 1048576);
}
async function launchChrome() {
  const dir = mkdtempSync(join(tmpdir(), 'morph-chromecmp-'));
  const port = 9400 + Math.floor(Math.random() * 400);
  const p = spawn('/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', [`--remote-debugging-port=${port}`, `--user-data-dir=${dir}`, '--headless=new', '--no-first-run', '--no-default-browser-check', '--use-mock-keychain', '--window-size=1280,800', 'about:blank'], { stdio: 'ignore' });
  for (let i = 0; i < 50; i++) { try { if ((await fetch(`http://127.0.0.1:${port}/json/version`)).ok) break; } catch {} await sleep(200); }
  return { proc: p, cdpUrl: `http://127.0.0.1:${port}`, close: async () => { p.kill('SIGTERM'); await sleep(2000); rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }); } };
}
async function run(kind, urls) {
  const inst = kind === 'chrome' ? await launchChrome()
    : await launchMorph({ ownProfile: true, extraArgs: kind === 'morph+adblock' ? [`--adblock=${process.cwd()}/../.cef/lists`] : [] });
  const b = await chromium.connectOverCDP(inst.cdpUrl);
  const ctx = b.contexts()[0];
  const first = ctx.pages()[0];
  const idle = footprintMB(tree(inst.proc.pid));
  // Same tab, one site after another (Morph has no tabs yet), 8 s on each.
  for (const u of urls) {
    await first.goto(u, { waitUntil: 'domcontentloaded', timeout: 60000 }).catch(() => {});
    await sleep(urls.length === 1 ? 15000 : 8000);
  }
  const pids = tree(inst.proc.pid);
  const mb = footprintMB(pids);
  const tabs = ctx.pages().length;
  await b.close(); await inst.close();
  return { kind, scenario: urls.length === 1 ? '1 page' : `${urls.length} sites`, idleMB: idle, loadedMB: mb, processes: pids.length, tabs };
}
const rows = [];
for (const urls of [ONE, FIVE]) for (const k of ['chrome', 'morph', 'morph+adblock']) { const r = await run(k, urls); rows.push(r); console.log(JSON.stringify(r)); }
console.log('\nscenario  browser        idle MB  loaded MB  processes  % of Chrome');
for (const r of rows) {
  const c = rows.find((x) => x.kind === 'chrome' && x.scenario === r.scenario);
  console.log(`${r.scenario.padEnd(9)} ${r.kind.padEnd(14)} ${String(r.idleMB).padStart(7)} ${String(r.loadedMB).padStart(10)} ${String(r.processes).padStart(10)}  ${Math.round((100 * r.loadedMB) / c.loadedMB)}%`);
}
