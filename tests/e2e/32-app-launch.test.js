// Daily driver D3: Morph opens like an app, can be offered as a browser, and a
// second launch leaves the running Morph's profile alone.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { launchMorph, morphBinary, RUNTIME_DIR } from '../lib/harness.js';

const MAC = process.platform === 'darwin';
const MARK = 'MORPH_OPENED_AS_APP';

function tempDir(t) {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), 'morph-app-')));
  // Not t.after: that would run before Morph is closed, which then writes it again.
  process.on('exit', () => rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }));
  return dir;
}
const discovery = (morph) => JSON.parse(readFileSync(join(RUNTIME_DIR, `${morph.proc.pid}.json`), 'utf8'));

function run(args, env = {}) {
  return new Promise((resolve) => {
    const p = spawn(morphBinary(), ['--insecure-mock-keychain', ...args], { env: { ...process.env, ...env }, stdio: ['ignore', 'pipe', 'pipe'] });
    let log = '';
    p.stderr.on('data', (d) => (log += d));
    const t = setTimeout(() => p.kill('SIGKILL'), 20000);
    p.on('exit', (code) => { clearTimeout(t); resolve({ code, log }); });
  });
}

test('the bundle says it opens web links and pages, and marks app launches', { skip: !MAC }, () => {
  const plist = join(morphBinary(), '../../Info.plist');
  const info = JSON.parse(execFileSync('plutil', ['-convert', 'json', '-o', '-', plist], { encoding: 'utf8' }));
  assert.deepEqual(info.CFBundleURLTypes.flatMap((u) => u.CFBundleURLSchemes), ['http', 'https']);
  const [page] = info.CFBundleDocumentTypes;
  assert.ok(page.LSItemContentTypes.includes('public.html'));
  assert.equal(page.LSHandlerRank, 'Alternate', 'never takes HTML files from another app');
  assert.equal(info.LSEnvironment[MARK], '1');
});

test('macOS is told why Morph asks for the camera and the rest', { skip: !MAC }, () => {
  const contents = join(morphBinary(), '../..');
  const apps = readdirSync(join(contents, 'Frameworks')).filter((f) => f.endsWith('.app')).map((f) => join(contents, 'Frameworks', f, 'Contents'));
  assert.ok(apps.length > 0);
  for (const app of [contents, ...apps]) {
    const info = JSON.parse(execFileSync('plutil', ['-convert', 'json', '-o', '-', join(app, 'Info.plist')], { encoding: 'utf8' }));
    for (const what of ['Camera', 'Microphone', 'Location', 'BluetoothAlways', 'LocalNetwork', 'WebBrowserPublicKeyCredential']) {
      assert.match(info[`NS${what}UsageDescription`] ?? '', /^(Sites you allow|Morph|You) can then .+\.$/, `${what} in ${app}`);
    }
  }
});

test('opened as an app, Morph shows a window on the kept profile, and passes the mark to nothing', { skip: !MAC }, async (t) => {
  const config = tempDir(t);
  const morph = await launchMorph({ ownProfile: true, lifeline: false, extraArgs: ['--test-only-background'], env: { [MARK]: '1', MORPH_CONFIG_DIR: config } });
  t.after(() => morph.close());
  assert.equal(discovery(morph).surface, 'headed');
  assert.equal(discovery(morph).profile, join(config, 'Profile'));
  const helpers = execFileSync('pgrep', ['-P', String(morph.proc.pid)], { encoding: 'utf8' }).trim().split('\n');
  assert.ok(helpers.length > 0);
  const seen = execFileSync('ps', ['-E', '-ww', '-o', 'command=', '-p', helpers.join(',')], { encoding: 'utf8' });
  assert.match(seen, /MORPH_CONFIG_DIR=/, 'positive control: ps shows what helpers inherit');
  assert.ok(!seen.includes(MARK));
});

test('only a window the person opened may use their profile', async (t) => {
  const config = tempDir(t);
  const own = join(config, 'Profile');
  mkdirSync(own, { mode: 0o700 });
  const { code, log } = await run([`--profile-dir=${own}`], { MORPH_CONFIG_DIR: config });
  assert.equal(code, 2, log);
  assert.match(log, /only a window they open can use it/);
  assert.ok(!existsSync(join(own, 'default')));
});

test('a second launch leaves the running profile alone, even with other settings', { skip: !MAC }, async (t) => {
  const profileDir = tempDir(t);
  const morph = await launchMorph({ profileDir });
  t.after(() => morph.close());
  const key = join(profileDir, 'morph-key');
  assert.equal(readFileSync(key, 'utf8'), 'public');
  // Without --insecure-mock-keychain. It must not get as far as the Keychain:
  // the refusing prompt would show up as an error.
  const again = await new Promise((resolve) => {
    const p = spawn(morphBinary(), [`--profile-dir=${profileDir}`, '--test-only-no-keychain-prompt', '--url=about:blank'], { stdio: ['ignore', 'pipe', 'pipe'] });
    let log = '';
    p.stderr.on('data', (d) => (log += d));
    p.on('exit', (code) => resolve({ code, log }));
  });
  assert.equal(again.code, 0, again.log);
  assert.match(again.log, /already running/);
  assert.equal(readFileSync(key, 'utf8'), 'public');
  assert.match(morph.log(), /has no window; ignored/, 'an off-screen Morph has no tabs to add to');
});
