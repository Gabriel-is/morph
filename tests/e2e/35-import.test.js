// Daily driver D6 and D7: bookmarks and history come over from another
// Chromium browser's profile folder. Every profile here is made up.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, symlinkSync, writeFileSync } from 'node:fs';
import { hostname, tmpdir } from 'node:os';
import { join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { launchMorph, morphBinary } from '../lib/harness.js';

const WINDOW = ['--headed', '--test-only-background', '--test-only-approval=allow', '--no-restore'];
// Chromium counts microseconds from 1601; it forgets visits older than 90 days.
const DAY = 86400e6;
const now = (Date.now() + 11644473600000) * 1000;

function folder(t, name) {
  const dir = mkdtempSync(join(tmpdir(), name));
  // Not t.after: that would run before Morph is closed, which then writes it again.
  process.on('exit', () => rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }));
  return dir;
}

const mark = (name, url) => ({ type: 'url', name, url, id: '9', guid: 'not-one', date_added: String(now - DAY) });
const dir = (name, ...children) => ({ type: 'folder', name, children, id: '9', date_added: String(now - DAY) });

/** A made-up browser: <root>/Default with bookmarks, history, and things Morph must not take. */
function otherBrowser(t) {
  const from = join(folder(t, 'morph-other-'), 'Default');
  mkdirSync(from);
  writeFileSync(join(from, 'Bookmarks'), JSON.stringify({
    checksum: 'wrong',
    roots: {
      bookmark_bar: dir('Bar', mark('On the bar', 'https://bar.test/'), dir('Отпуск "q" & <b>', mark('Deep', 'https://deep.test/?a=1&b=2'), dir('Deeper', mark('Deepest', 'https://deepest.test/')))),
      other: dir('Other', mark('Tidy up', 'javascript:void(0)')),
      synced: dir('Phone', mark('From the phone', 'https://phone.test/')),
    },
    version: 1,
  }));
  // Where a signed-in browser keeps the bookmarks of the account.
  writeFileSync(join(from, 'AccountBookmarks'), JSON.stringify({ roots: { bookmark_bar: dir('Bar', mark('In the account', 'https://account.test/')) }, version: 1 }));
  const db = new DatabaseSync(join(from, 'History'));
  // Another version of Chromium: fewer columns than ours, and one more.
  db.exec(`create table urls(id integer primary key, url text, title text, visit_count integer, typed_count integer, last_visit_time integer, hidden integer, future text);
    create table visits(id integer primary key, url integer, visit_time integer, from_visit integer, transition integer, visit_duration integer);`);
  const add = (id, url, title, ...ago) => {
    db.prepare('insert into urls values (?, ?, ?, ?, 1, ?, 0, null)').run(id, url, title, ago.length, now - ago.at(-1) * DAY);
    for (const d of ago) db.prepare('insert into visits(url, visit_time, from_visit, transition, visit_duration) values (?, ?, 0, 805306369, 5)').run(id, now - d * DAY);
  };
  add(7, 'https://often.test/', "Here, there and it's", 3, 2, 1);
  add(8, 'https://once.test/', 'Once', 2);
  add(9, 'file:///etc/hosts', 'a local file', 1);
  add(10, 'javascript:alert(1)', 'a script', 1);
  db.close();
  writeFileSync(join(from, 'Cookies'), 'not for Morph');
  writeFileSync(join(from, 'Login Data'), 'not for Morph');
  return from;
}

function run(args) {
  return new Promise((resolve) => {
    const p = spawn(morphBinary(), ['--insecure-mock-keychain', ...args], { stdio: ['ignore', 'pipe', 'pipe'] });
    let log = '';
    p.stdout.on('data', (d) => (log += d));
    p.stderr.on('data', (d) => (log += d));
    const timer = setTimeout(() => p.kill('SIGKILL'), 20000);
    p.on('exit', (code) => { clearTimeout(timer); resolve({ code, log }); });
  });
}

async function open(t, profileDir, ...extraArgs) {
  const morph = await launchMorph({ url: 'about:blank', profileDir, loopback: true, extraArgs: [...WINDOW, ...extraArgs] });
  t.after(() => morph.close());
  const browser = await morph.connectPlaywright();
  const page = browser.contexts()[0].pages()[0];
  /** What Chromium itself says it has. */
  const bookmarks = async () => {
    await page.goto('chrome://bookmarks');
    return page.evaluate(async () => {
      const lines = [];
      const walk = (n, path) => {
        if (n.url) lines.push(`${path}/${n.title} ${n.url}`);
        for (const c of n.children ?? []) walk(c, c.url ? path : `${path}/${c.title}`);
      };
      const [root] = await chrome.bookmarks.getTree();
      for (const c of root.children) walk(c, { 'bookmarks-bar': 'bar', other: 'other' }[c.folderType] ?? c.title);
      return lines.sort();
    });
  };
  const addBookmark = async (title, url) => {
    await page.goto('chrome://bookmarks');
    await page.evaluate(async ([title, url]) => {
      const [root] = await chrome.bookmarks.getTree();
      const bar = root.children.find((c) => c.folderType === 'bookmarks-bar');
      await chrome.bookmarks.create({ parentId: bar.id, title, url });
    }, [title, url]);
  };
  const history = async () => {
    await page.goto('chrome://history');
    await page.waitForTimeout(1500);
    return page.evaluate(() => {
      const out = [];
      const walk = (n) => {
        for (const e of n.querySelectorAll('*')) {
          if (e.localName === 'history-item') out.push(e.item?.url ?? e.item?.title);
          if (e.shadowRoot) walk(e.shadowRoot);
        }
      };
      walk(document);
      return [...new Set(out)].sort();
    });
  };
  const close = async () => { await browser.close(); assert.equal((await morph.close()).code, 0, morph.log()); };
  return { morph, bookmarks, addBookmark, history, close };
}

const THEIRS = [
  'bar/In the account https://account.test/',
  'bar/On the bar https://bar.test/',
  'bar/Отпуск "q" & <b>/Deep https://deep.test/?a=1&b=2',
  'bar/Отпуск "q" & <b>/Deeper/Deepest https://deepest.test/',
  'other/From the phone https://phone.test/',
  'other/Tidy up javascript:void(0)',
];
const visits = (profile) => {
  const db = new DatabaseSync(join(profile, 'default/History'), { readOnly: true });
  try {
    return db.prepare("select url, visit_count n, (select count(*) from visits v where v.url = u.id) v from urls u where url like '%.test/' order by url").all().map((r) => `${r.url} ${r.n} ${r.v}`);
  } finally {
    db.close();
  }
};

test('into a new profile: bookmarks keep their folders, history shows, nothing else is taken', async (t) => {
  const from = otherBrowser(t);
  const before = readFileSync(join(from, 'History'));
  const profile = folder(t, 'morph-import-');
  const morph = await open(t, profile, `--import-from=${from}`);
  assert.match(morph.morph.log(), /imported 6 bookmarks and 4 visits/);
  assert.deepEqual(await morph.bookmarks(), THEIRS);
  assert.deepEqual(await morph.history(), ['https://often.test/', 'https://once.test/']);
  assert.ok(!/often|bar\.test|Отпуск/.test(morph.morph.log()), 'the log names no page');
  await morph.close();
  assert.deepEqual(visits(profile), ['https://often.test/ 3 3', 'https://once.test/ 1 1']);
  assert.ok(!existsSync(join(profile, 'default/morph-import')), 'the copy is gone');
  assert.deepEqual(readFileSync(join(from, 'History')), before, 'their file is untouched');
});

test('into a profile in use: what was there stays, and a second import adds nothing', async (t) => {
  const from = otherBrowser(t);
  const profile = folder(t, 'morph-import-');
  const first = await open(t, profile);
  await first.addBookmark('Mine', 'https://mine.test/');
  await first.bookmarks();
  await new Promise((r) => setTimeout(r, 3500)); // Chromium saves bookmarks a little later
  await first.close();
  // Chromium's own encrypted copy, which must not win over what we import.
  if (process.platform === 'darwin') assert.ok(existsSync(join(profile, 'default/EncryptedBookmarks2')));

  for (const said of [/imported 6 bookmarks and 4 visits/, /imported 0 bookmarks and 0 visits/]) {
    const again = await open(t, profile, `--import-from=${from}`);
    assert.match(again.morph.log(), said);
    assert.deepEqual(await again.bookmarks(), ['bar/Mine https://mine.test/', ...THEIRS].sort());
    await again.close();
    assert.deepEqual(visits(profile), ['https://often.test/ 3 3', 'https://once.test/ 1 1']);
  }
  assert.equal(statSync(join(profile, 'default/Bookmarks')).mode & 0o077, 0);

  // A damaged file, either one, leaves all of that as it was.
  for (const file of ['Bookmarks', 'History']) {
    const bad = otherBrowser(t);
    writeFileSync(join(bad, file), 'damaged'.repeat(1000));
    const kept = readFileSync(join(profile, 'default/Bookmarks'), 'utf8');
    const { code, log } = await run([`--profile-dir=${profile}`, `--import-from=${bad}`]);
    assert.equal(code, 2, log);
    assert.equal(readFileSync(join(profile, 'default/Bookmarks'), 'utf8'), kept);
    assert.deepEqual(visits(profile), ['https://often.test/ 3 3', 'https://once.test/ 1 1']);
  }
});

test('a damaged file stops the import and changes nothing', async (t) => {
  for (const file of ['Bookmarks', 'History']) {
    const from = otherBrowser(t);
    writeFileSync(join(from, file), 'this is neither JSON nor SQLite'.repeat(200));
    const profile = folder(t, 'morph-import-');
    const { code, log } = await run([`--profile-dir=${profile}`, `--import-from=${from}`]);
    assert.equal(code, 2, log);
    assert.match(log, new RegExp(`import: can't (read|import) the ${file.toLowerCase()} in`));
    for (const f of ['Bookmarks', 'History', 'morph-import']) assert.ok(!existsSync(join(profile, 'default', f)), `${file}: ${f}`);
  }
});

test('Morph refuses a folder with nothing in it, a browser that is open, and a temporary profile', async (t) => {
  const from = otherBrowser(t);
  const profile = folder(t, 'morph-import-');
  const empty = await run([`--profile-dir=${profile}`, `--import-from=${join(from, '..')}`]);
  assert.equal(empty.code, 2, empty.log);
  assert.match(empty.log, /Profile Path/);

  const temporary = await run([`--import-from=${from}`]);
  assert.equal(temporary.code, 2, temporary.log);
  assert.match(temporary.log, /a profile that's kept/);

  // Stand in for the open browser with a Morph of our own.
  const other = await open(t, folder(t, 'morph-import-'));
  const linked = join(folder(t, 'morph-other-'), 'link');
  symlinkSync(from, linked);
  for (const lock of [join(from, '..', 'SingletonLock'), join(from, 'SingletonLock')]) {
    symlinkSync(`${hostname()}-${other.morph.proc.pid}`, lock);
    for (const path of [from, linked]) {
      const busy = await run([`--profile-dir=${profile}`, `--import-from=${path}`]);
      assert.equal(busy.code, 2, busy.log);
      assert.match(busy.log, /quit the browser/);
    }
    rmSync(lock);
  }
});
