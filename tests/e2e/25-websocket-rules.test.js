// Tracking bite H7: how Morph loads its WebSocket-blocking extension. Chromium
// writes into an extension's folder, so it must never run from inside the app
// (what it blocks is covered by test 24).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { launchMorph, morphBinary, serveFixtures } from '../lib/harness.js';

const mac = process.platform === 'darwin';
const RULES = 'morph-websocket-blocking';
const COMPILED = join(RULES, '_metadata', 'generated_indexed_rulesets');
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const net = (port) => [`--host-resolver-rules=MAP * 127.0.0.1:${port}`, '--ignore-certificate-errors'];

/** A temp folder that's removed last. node:test runs t.after hooks in the
 * order they're added, which would delete a profile under a running Morph;
 * `later(fn)` runs newest first, like defer. */
function tempDir(t) {
  const dir = mkdtempSync(join(tmpdir(), 'morph-test-'));
  const steps = [];
  t.after(async () => {
    for (const step of steps.reverse()) await step();
    execFileSync('/bin/chmod', ['-R', 'u+w', dir]); // one test makes files read-only
    rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  });
  return { dir, later: (fn) => steps.push(fn) };
}

test('Morph runs from a read-only app and leaves the app untouched', { skip: !mac && 'macOS bundle layout' }, async (t) => {
  const { dir, later } = tempDir(t);
  const app = join(dir, 'morph.app');
  // -c: an APFS clone, so the copy takes almost no space.
  execFileSync('/bin/cp', ['-Rc', dirname(dirname(dirname(morphBinary()))), app]);
  const resources = join(app, 'Contents/Resources');
  const files = () => readdirSync(resources, { recursive: true }).sort();
  const before = files();
  execFileSync('/bin/chmod', ['-R', 'a-w', resources]);
  const profileDir = join(dir, 'profile');
  const old = process.env.MORPH_BIN;
  process.env.MORPH_BIN = join(app, 'Contents/MacOS/morph');
  let morph;
  try { morph = await launchMorph({ profileDir }); } finally { if (old === undefined) delete process.env.MORPH_BIN; else process.env.MORPH_BIN = old; }
  later(() => morph.close());
  for (let i = 0; i < 100 && !existsSync(join(profileDir, COMPILED)); i++) await wait(100);
  assert.ok(existsSync(join(profileDir, COMPILED)), 'Chromium took the rules, from the profile');
  await morph.close();
  assert.deepEqual(files(), before, 'nothing was written into the app');
  execFileSync('/usr/bin/codesign', ['--verify', '--deep', '--strict', app]);
});

test('if the profile copy cannot be made, Morph still starts and says WebSockets are not blocked', async (t) => {
  const { dir: profileDir, later } = tempDir(t);
  writeFileSync(join(profileDir, RULES), 'a file is in the way');
  const morph = await launchMorph({ profileDir });
  later(() => morph.close());
  assert.match(morph.log(), /WARNING: WebSocket connections to trackers are NOT blocked: /);
});

test("an extension the caller loads works next to Morph's", async (t) => {
  const { dir, later } = tempDir(t);
  const mine = join(dir, 'mine');
  mkdirSync(mine);
  writeFileSync(join(mine, 'manifest.json'), JSON.stringify({
    manifest_version: 3, name: 'test', version: '1', permissions: ['declarativeNetRequest'],
    declarative_net_request: { rule_resources: [{ id: 'r', enabled: true, path: 'r.json' }] },
  }));
  writeFileSync(join(mine, 'r.json'), JSON.stringify([{ id: 1, action: { type: 'block' }, condition: { requestDomains: ['mine.test'], resourceTypes: ['websocket'] } }]));
  const site = await serveFixtures({ tls: true });
  later(() => site.close());
  const morph = await launchMorph({ url: 'https://news.morph.test/hello.html', loopback: true, extraArgs: [...net(site.port), `--load-extension=${mine}`] });
  later(() => morph.close());
  const b = await morph.connectPlaywright();
  later(() => b.close());
  const page = b.contexts()[0].pages().find((p) => p.url().includes('hello.html'));
  await page.evaluate(() => Promise.all(['mine.test', 'www.google-analytics.com', 'other.test'].map((h) => new Promise((r) => { new WebSocket(`wss://${h}/live`).onclose = r; }))));
  assert.deepEqual(site.requests.filter((r) => r.ws).map((r) => r.host), ['other.test']);
});
