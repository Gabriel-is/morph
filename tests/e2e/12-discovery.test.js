// Security design bite 3: discovery file + per-launch token on the socket.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, readFileSync, statSync, writeFileSync, rmSync } from 'node:fs';
import { createConnection } from 'node:net';
import { join } from 'node:path';
import { launchMorph, connectBridge, RUNTIME_DIR, morphBinary } from '../lib/harness.js';

const discovery = (pid) => join(RUNTIME_DIR, `${pid}.json`);
/** Send lines to the socket and collect what comes back until it closes or times out. */
function talk(path, lines, ms = 1500) {
  return new Promise((resolve) => {
    const c = createConnection(path);
    let buf = '';
    c.on('data', (d) => (buf += d));
    c.on('connect', () => { for (const l of lines) c.write(l + '\n'); });
    c.on('close', () => resolve({ buf, closed: true }));
    c.on('error', () => {});
    setTimeout(() => { c.destroy(); resolve({ buf, closed: false }); }, ms);
  });
}

test('writes an owner-only discovery file with socket and token, removed on exit', async () => {
  const morph = await launchMorph({ ownProfile: true, socket: true });
  const f = discovery(morph.proc.pid);
  assert.ok(existsSync(f), 'discovery file missing');
  assert.equal(statSync(RUNTIME_DIR).mode & 0o777, 0o700, 'runtime dir must be 0700');
  assert.equal(statSync(f).mode & 0o777, 0o600, 'discovery file must be 0600');
  const d = JSON.parse(readFileSync(f, 'utf8'));
  assert.equal(d.pid, morph.proc.pid);
  assert.equal(d.socket, morph.socketPath);
  assert.match(d.token, /^[0-9a-f]{64}$/, '256-bit hex token');
  assert.doesNotMatch(morph.log(), new RegExp(d.token), 'token must never be logged');
  await morph.close();
  assert.equal(existsSync(f), false, 'discovery file must be removed on exit');
});

test('the socket refuses clients without the right token', async () => {
  const morph = await launchMorph({ ownProfile: true, socket: true });
  try {
    const cdp = JSON.stringify({ id: 1, method: 'Runtime.evaluate', params: { expression: '1+1', returnByValue: true } });
    const none = await talk(morph.socketPath, [cdp]);
    assert.doesNotMatch(none.buf, /"result"/);
    assert.match(none.buf, /auth required/);
    assert.ok(none.closed, 'connection must be closed');
    const wrong = await talk(morph.socketPath, [JSON.stringify({ 'morph.auth': '0'.repeat(64) }), cdp]);
    assert.doesNotMatch(wrong.buf, /"result"/);
    assert.match(wrong.buf, /bad token/);
    const { token } = JSON.parse(readFileSync(discovery(morph.proc.pid), 'utf8'));
    const right = await talk(morph.socketPath, [JSON.stringify({ 'morph.auth': token }), cdp]);
    assert.match(right.buf, /"value":2/, 'authenticated client gets results');
  } finally {
    await morph.close();
  }
});

test('the bridge authenticates automatically from the discovery file', async (t) => {
  const morph = await launchMorph({ ownProfile: true, socket: true, url: 'data:text/html,<title>Auth ok</title>' });
  t.after(() => morph.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  assert.equal((await mcp.tool('get_url')).title, 'Auth ok');
});

test('stale discovery files of dead pids are swept at startup', async () => {
  const stale = join(RUNTIME_DIR, '999999.json');
  writeFileSync(stale, JSON.stringify({ pid: 999999, socket: '/nonexistent', token: 'x' }), { mode: 0o600 });
  const morph = await launchMorph({ ownProfile: true, socket: true });
  await morph.close();
  assert.equal(existsSync(stale), false);
});

test('a slow-dripping client cannot lock out the real one', { timeout: 30000 }, async (t) => {
  const morph = await launchMorph({ ownProfile: true, socket: true, url: 'data:text/html,<title>Not locked out</title>' });
  t.after(() => morph.close());
  // Attacker: one byte per second, never a newline.
  const slow = createConnection(morph.socketPath);
  slow.on('error', () => {});
  const drip = setInterval(() => slow.write('x'), 1000);
  t.after(() => { clearInterval(drip); slow.destroy(); });
  await new Promise((r) => setTimeout(r, 500));
  const { connectBridge } = await import('../lib/harness.js');
  const started = Date.now();
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  assert.equal((await mcp.tool('get_url')).title, 'Not locked out');
  assert.ok(Date.now() - started < 3000, `real client waited ${Date.now() - started} ms`);
});

test('an over-long runtime path falls back to a short socket path', { timeout: 30000 }, async () => {
  const { spawn } = await import('node:child_process');
  const { mkdirSync, mkdtempSync } = await import('node:fs');
  const { tmpdir } = await import('node:os');
  const long = join(mkdtempSync(join(tmpdir(), 'morph-long-')), 'x'.repeat(60), 'run');
  mkdirSync(long, { recursive: true, mode: 0o700 });
  const p = spawn(morphBinary(), ['--url=about:blank', '--cdp-port=0', '--lifeline-fd=3'], {
    env: { ...process.env, MORPH_RUNTIME_DIR: long }, stdio: ['ignore', 'pipe', 'pipe', 'pipe'],
  });
  let log = '';
  p.stderr.on('data', (d) => (log += d));
  for (let i = 0; i < 100 && !log.includes('CDP on unix socket'); i++) await new Promise((r) => setTimeout(r, 100));
  try {
    const d = JSON.parse(readFileSync(join(long, `${p.pid}.json`), 'utf8'));
    assert.ok(Buffer.byteLength(d.socket) <= 103, `socket path too long: ${d.socket}`);
    assert.match(d.socket, new RegExp(`^/tmp/morph-${process.getuid()}/${p.pid}\\.sock$`));
    assert.ok(existsSync(d.socket), 'fallback socket must exist');
  } finally {
    p.stdio[3].destroy();
    await new Promise((r) => p.once('exit', r));
    rmSync(join(long, '..', '..'), { recursive: true, force: true });
  }
});

test('an explicit --cdp-socket leaves its folder permissions alone', { timeout: 30000 }, async () => {
  const { mkdtempSync, chmodSync } = await import('node:fs');
  const { tmpdir } = await import('node:os');
  const dir = mkdtempSync(join(tmpdir(), 'morph-own-'));
  chmodSync(dir, 0o755);
  const morph = await launchMorph({ ownProfile: true, socket: true, extraArgs: [`--cdp-socket=${join(dir, 's.sock')}`] });
  try {
    for (let i = 0; i < 50 && !existsSync(join(dir, 's.sock')); i++) await new Promise((r) => setTimeout(r, 100));
    assert.equal(statSync(dir).mode & 0o777, 0o755, 'folder permissions must not change');
    assert.equal(statSync(join(dir, 's.sock')).mode & 0o777, 0o600, 'socket must be 0600 from birth');
  } finally {
    await morph.close();
    rmSync(dir, { recursive: true, force: true });
  }
});
