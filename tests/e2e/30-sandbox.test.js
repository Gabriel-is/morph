// Security bite 10: Chromium's sandbox is on. A page runs in a renderer the
// kernel confines, so a hostile page that takes over its renderer still can't
// read your files. Asked of the kernel (sandbox_check), not of Chromium.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { join } from 'node:path';
import { launchMorph, serveFixtures, connectBridge, ROOT, RUNTIME_DIR } from '../lib/harness.js';

const mac = process.platform === 'darwin';

/** Morph's child processes: [{ pid, type }] (type: renderer, gpu-process, utility...). */
function helpers(morph) {
  return execFileSync('ps', ['-axww', '-o', 'pid=,ppid=,command=']).toString().split('\n')
    .map((l) => l.trim().match(/^(\d+)\s+(\d+)\s+(.*)$/))
    .filter((m) => m && Number(m[2]) === morph.proc.pid)
    .map((m) => ({ pid: Number(m[1]), type: m[3].match(/--type=(\S+)/)?.[1] ?? '?', sub: m[3].match(/--utility-sub-type=(\S+)/)?.[1] }));
}

/** Each helper with `boxed` (sandboxed) and `reads` (may read `path`), from the kernel. */
function checked(t, list, path) {
  const dir = mkdtempSync(join(tmpdir(), 'morph-sandbox-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const bin = join(dir, 'sandbox_check');
  execFileSync('cc', ['-o', bin, join(ROOT, 'tests/lib/sandbox_check.c')]);
  const out = execFileSync(bin, [path, ...list.map((h) => String(h.pid))]).toString().trim().split('\n');
  return list.map((h, i) => {
    const [pid, boxed, reads] = out[i].split(' ').map(Number);
    assert.equal(pid, h.pid);
    return { ...h, boxed: boxed === 1, reads: reads === 1 };
  });
}

const discovery = (morph) => JSON.parse(readFileSync(join(RUNTIME_DIR, `${morph.proc.pid}.json`), 'utf8'));

async function open(t, extraArgs = []) {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('hello.html'), extraArgs });
  t.after(() => morph.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  assert.equal((await mcp.tool('get_url')).title, 'Morph Fixture: Hello', 'the page must really load');
  return morph;
}

/** A file of ours outside the profile: what a hostile page would go for. */
function privateFile(t) {
  const dir = mkdtempSync(join(homedir(), '.morph-test-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  writeFileSync(join(dir, 'private.txt'), 'private');
  return join(dir, 'private.txt');
}

test('every helper is sandboxed, and pages cannot read your files', { skip: !mac }, async (t) => {
  const secret = privateFile(t);
  const morph = await open(t);
  const all = checked(t, helpers(morph), secret);
  for (const kind of ['renderer', 'gpu-process', 'network.mojom.NetworkService', 'storage.mojom.StorageService']) {
    assert.ok(all.some((h) => h.type === kind || h.sub === kind), `no ${kind} among ${JSON.stringify(all)}`);
  }
  for (const h of all) assert.ok(h.boxed, `not sandboxed: ${JSON.stringify(h)}`);
  for (const h of all.filter((h) => h.type === 'renderer' || h.type === 'gpu-process')) {
    assert.ok(!h.reads, `can read files in your home folder: ${JSON.stringify(h)}`);
  }
  assert.equal(discovery(morph).sandbox, true);
  assert.doesNotMatch(morph.log(), /sandbox is OFF/);
});

test('--no-sandbox turns it off, says so, and is recorded', { skip: !mac }, async (t) => {
  const morph = await open(t, ['--no-sandbox']);
  const renderers = checked(t, helpers(morph).filter((h) => h.type === 'renderer'), privateFile(t));
  assert.ok(renderers.length > 0);
  // The positive control: the check can tell a sandboxed process from one that isn't.
  for (const h of renderers) assert.deepEqual([h.boxed, h.reads], [false, true], JSON.stringify(h));
  assert.match(morph.log(), /WARNING: Chromium's sandbox is OFF/);
  assert.equal(discovery(morph).sandbox, false);
});
