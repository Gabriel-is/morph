// Daily driver D2 (security design 5): a kept profile's cookies are encrypted
// with a key in Morph's own Keychain item, not with Chromium's public test key.
//
// The part that uses a Keychain runs with MORPH_TEST_KEYCHAIN=1, and only ever
// on a throwaway Keychain under a temporary HOME, never the real one.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { createDecipheriv, pbkdf2Sync } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { launchMorph, morphBinary, serveFixtures } from '../lib/harness.js';

const MAC = process.platform === 'darwin';
const ITEM = 'MorphApp Safe Storage';
const SECRET = 'a-made-up-session-id';
/** Chromium's test keys, by format: anyone can derive them. v11 is what it
 * uses in a profile folder of our choosing (browser_process_impl.cc). */
const PUBLIC_KEYS = Object.fromEntries([['v10', 'saltysalt'], ['v11', 'pepper']].map(([tag, salt]) => [tag, pbkdf2Sync('mock_password', salt, 1003, 16, 'sha1')]));

function tempDir(t, name) {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), name)));
  // Not t.after: that would run before Morph is closed, which then writes it again.
  process.on('exit', () => rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }));
  return dir;
}

/** What someone holding only the profile's files can read of a cookie. */
function stolen(profile, name) {
  const db = new DatabaseSync(join(profile, 'default/Cookies'), { readOnly: true });
  try {
    const row = db.prepare('SELECT value, encrypted_value FROM cookies WHERE name = ?').get(name);
    assert.ok(row, `cookie ${name} was saved`);
    if (row.value) return row.value;
    const data = Buffer.from(row.encrypted_value);
    const key = PUBLIC_KEYS[data.subarray(0, 3).toString()];
    assert.ok(key, `a format this test knows, not ${data.subarray(0, 3)}`);
    const d = createDecipheriv('aes-128-cbc', key, Buffer.alloc(16, ' ')).setAutoPadding(false);
    return Buffer.concat([d.update(data.subarray(3)), d.final()]).toString('latin1');
  } finally {
    db.close();
  }
}

/** Open the fixture page, maybe save the cookie, and return document.cookie. */
async function visit(t, site, opts, save) {
  const morph = await launchMorph({ url: site.url('hello.html'), loopback: true, ...opts });
  t.after(() => morph.close());
  const browser = await morph.connectPlaywright();
  let page;
  for (let i = 0; i < 100 && !page; i++) {
    page = browser.contexts().flatMap((c) => c.pages()).find((p) => p.url() === site.url('hello.html'));
    if (!page) await new Promise((r) => setTimeout(r, 100));
  }
  const cookie = await page.evaluate((c) => { if (c) document.cookie = c; return document.cookie; }, save ? `sid=${SECRET}; max-age=86400` : '');
  await browser.close();
  await morph.close();
  return { cookie, log: morph.log() };
}

function run(args, env = {}) {
  return new Promise((resolve) => {
    const p = spawn(morphBinary(), args, { env: { ...process.env, ...env }, stdio: ['ignore', 'pipe', 'pipe'] });
    let log = '';
    p.stderr.on('data', (d) => (log += d));
    const t = setTimeout(() => p.kill('SIGKILL'), 20000);
    p.on('exit', (code) => { clearTimeout(t); resolve({ code, log }); });
  });
}

test('the bundle has its own Keychain item, not Chromium\'s', { skip: !MAC }, () => {
  const lib = join(morphBinary(), '../../Frameworks/Chromium Embedded Framework.framework/Chromium Embedded Framework');
  const data = readFileSync(lib);
  assert.ok(data.includes(`${ITEM}\0`));
  assert.ok(!data.includes('Chromium Safe Storage'));
});

test('positive control: with the public key, a saved cookie can be read from the files, and Morph warns', { skip: !MAC }, async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const profileDir = tempDir(t, 'morph-key-');
  const { log } = await visit(t, site, { profileDir }, true);
  assert.ok(stolen(profileDir, 'sid').includes(SECRET));
  assert.match(log, /WARNING: saved cookies and passwords can be read/);
});

test('a profile with a real key is never opened with the public one', { skip: !MAC }, async (t) => {
  const profileDir = tempDir(t, 'morph-key-');
  writeFileSync(join(profileDir, 'morph-key'), 'keychain');
  const { code, log } = await run([`--profile-dir=${profileDir}`, '--insecure-mock-keychain']);
  assert.equal(code, 2, log);
  assert.match(log, /would lose its saved cookies/);
  assert.ok(!existsSync(join(profileDir, 'default')), 'Chromium never started');
});

/** A HOME whose default Keychain is a throwaway one. */
function throwawayKeychain(t) {
  const home = tempDir(t, 'morph-home-');
  mkdirSync(join(home, 'Library/Preferences'), { recursive: true });
  mkdirSync(join(home, 'Library/Keychains'));
  const file = join(home, 'Library/Keychains/test.keychain-db');
  const env = { ...process.env, HOME: home, CFFIXED_USER_HOME: home };
  const security = (...args) => execFileSync('security', args, { env, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] });
  // Read first: go on only if the real Keychain is out of reach from this HOME.
  let before = '';
  try { before = security('default-keychain'); } catch { /* none here: good */ }
  assert.ok(!`${before}${security('list-keychains')}`.includes('login.keychain'), 'the real Keychain must be out of reach');
  security('create-keychain', '-p', 'test', file);
  security('default-keychain', '-s', file);
  security('list-keychains', '-s', file);
  security('set-keychain-settings', file);
  security('unlock-keychain', '-p', 'test', file);
  assert.equal(security('default-keychain').trim(), `"${file}"`);
  return { file, security, env: { HOME: home, CFFIXED_USER_HOME: home } };
}

test('with a real key, the files alone give nothing away, and Morph still reads its cookies', { skip: !MAC || process.env.MORPH_TEST_KEYCHAIN !== '1' }, async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const { file, security, env } = throwawayKeychain(t);
  const profileDir = tempDir(t, 'morph-key-');
  const real = { profileDir, realKeychain: true, env };

  await visit(t, site, real, true);
  assert.match(security('find-generic-password', '-s', ITEM, file), /"acct"<blob>="Chromium"/);
  assert.ok(!stolen(profileDir, 'sid').includes(SECRET));
  assert.equal((await visit(t, site, real, false)).cookie, `sid=${SECRET}`, 'read back after a restart');
  assert.equal(readFileSync(join(profileDir, 'morph-key'), 'utf8'), 'keychain');

  // The key can't be read (here: locked; with a person: "Deny"). Morph stops
  // and leaves the cookies alone.
  security('lock-keychain', file);
  const denied = await run([`--profile-dir=${profileDir}`, '--test-only-no-keychain-prompt'], env);
  assert.equal(denied.code, 2, denied.log);
  assert.match(denied.log, /couldn't read .* from your Keychain/);
  security('unlock-keychain', '-p', 'test', file);
  assert.equal((await visit(t, site, real, false)).cookie, `sid=${SECRET}`, 'nothing was lost');
});

test('a profile saved with the public key moves to a real one, once', { skip: !MAC || process.env.MORPH_TEST_KEYCHAIN !== '1' }, async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const { env } = throwawayKeychain(t);
  const profileDir = tempDir(t, 'morph-key-');
  await visit(t, site, { profileDir }, true);
  const real = { profileDir, realKeychain: true, env };
  const moved = await visit(t, site, real, true);
  assert.match(moved.log, /sign in again, once/);
  assert.ok(!stolen(profileDir, 'sid').includes(SECRET));
  const after = await visit(t, site, real, false);
  assert.equal(after.cookie, `sid=${SECRET}`);
  assert.doesNotMatch(after.log, /sign in again/);
});
