// Daily driver D5 and D8: things Chromium already does in Morph's window, kept
// working. All data is made up; the home folder and the key are throwaway.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { launchMorph } from '../lib/harness.js';

const mac = process.platform === 'darwin';
const WINDOW = ['--headed', '--test-only-background', '--test-only-approval=allow'];

function folder(t, name) {
  const dir = mkdtempSync(join(tmpdir(), name));
  // Not t.after: that would run before Morph is closed, which then writes it again.
  process.on('exit', () => rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }));
  return dir;
}

async function until(what, check) {
  for (let i = 0; i < 150; i++) {
    const got = await check();
    if (got) return got;
    await new Promise((r) => setTimeout(r, 100));
  }
  assert.fail(`never happened: ${what}`);
}

function rows(file, sql) {
  const db = new DatabaseSync(file, { readOnly: true });
  try {
    return db.prepare(sql).all().map((r) => ({ ...r }));
  } finally {
    db.close();
  }
}

// No Playwright here: it takes downloads over for itself.
test('a download lands in Downloads, marked as from the internet, and is listed', { skip: !mac }, async (t) => {
  const site = createServer((req, res) => {
    if (req.url === '/file') {
      res.writeHead(200, { 'content-type': 'application/octet-stream', 'content-disposition': 'attachment; filename="made-up.bin"' });
      return res.end('hello');
    }
    res.writeHead(200, { 'content-type': 'text/html' });
    res.end('<a href="/file">get</a><script>setTimeout(() => document.querySelector("a").click(), 500)</script>');
  });
  await new Promise((r) => site.listen(0, '127.0.0.1', r));
  t.after(() => site.close());
  const home = folder(t, 'morph-home-');
  mkdirSync(join(home, 'Downloads'));
  const profileDir = folder(t, 'morph-downloads-');
  const morph = await launchMorph({
    url: `http://127.0.0.1:${site.address().port}/`,
    profileDir,
    extraArgs: WINDOW,
    env: { HOME: home, CFFIXED_USER_HOME: home },
  });
  t.after(() => morph.close());

  const file = join(home, 'Downloads', 'made-up.bin');
  await until('the file arrives', () => existsSync(file));
  assert.equal(readFileSync(file, 'utf8'), 'hello');
  // This is what makes macOS check an app before it first runs.
  await until('the quarantine mark', () => execFileSync('xattr', [file], { encoding: 'utf8' }).includes('com.apple.quarantine'));
  // The record is marked finished just after the file is in place, and can't be
  // read while Morph has it open.
  await new Promise((r) => setTimeout(r, 2000));
  await morph.close();
  const listed = rows(join(profileDir, 'default/History'), 'select target_path, state from downloads');
  assert.equal(listed.length, 1);
  assert.ok(listed[0].target_path.endsWith('/Downloads/made-up.bin'), listed[0].target_path);
  assert.equal(listed[0].state, 1, 'finished');
});

test('passwords come in from a CSV, encrypted, and the page offers to delete the file', { skip: !mac }, async (t) => {
  const profileDir = folder(t, 'morph-passwords-');
  const csv = join(folder(t, 'morph-csv-'), 'made-up.csv');
  writeFileSync(csv, [
    'name,url,username,password,note',
    'a,https://a.test/login,made-up-user,Made-Up-Pw-1,',
    'b,https://b.test/,"comma, user","quote""Made-Up-Pw-2",a note',
    '',
  ].join('\n'));
  const morph = await launchMorph({ url: 'about:blank', profileDir, loopback: true, extraArgs: [...WINDOW, `--test-only-pick-file=${csv}`] });
  t.after(() => morph.close());
  const browser = await morph.connectPlaywright();
  const page = browser.contexts()[0].pages()[0];
  await page.goto('chrome://password-manager/settings');
  const select = page.getByText('Select file', { exact: true });
  const done = page.getByText('2 passwords imported', { exact: false });

  await select.click();
  await done.waitFor({ timeout: 15000 });
  assert.ok(existsSync(csv), 'the file is still there until the person says so');
  await page.getByText('made-up.csv', { exact: false }).first().waitFor();

  // Ticking its box deletes the plain-text file, within seconds: without
  // STARTUP_DONE (app.rs) one in four took 3 minutes.
  await page.getByRole('checkbox').first().click();
  await page.getByRole('button', { name: 'Close', exact: true }).click();
  await until('the CSV is gone', () => !existsSync(csv));

  await browser.close();
  await morph.close();
  const store = join(profileDir, 'default/Login Data');
  assert.deepEqual(rows(store, 'select origin_url, username_value from logins order by origin_url'), [
    { origin_url: 'https://a.test/login', username_value: 'made-up-user' },
    { origin_url: 'https://b.test/', username_value: 'comma, user' },
  ]);
  assert.ok(!readFileSync(store).includes('Made-Up-Pw'), 'no password in plain text');
  assert.ok(!morph.log().includes('Made-Up-Pw'), 'nor in the log');
});
