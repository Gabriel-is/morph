// Security design bite 4: morph-mcp finds Morph by itself (--instance /
// discovery), can --launch its own, and verifies the socket's server is
// really the Morph named in the discovery file (no squatters).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'node:net';
import { writeFileSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { launchMorph, bridgeWith, runBridge, RUNTIME_DIR, morphBinary } from '../lib/harness.js';

const isAlive = (pid) => { try { process.kill(pid, 0); return true; } catch { return false; } };

test('with no arguments, the bridge finds the only running Morph', { timeout: 30000 }, async (t) => {
  const morph = await launchMorph({ ownProfile: true, socket: true, url: 'data:text/html,<title>Found me</title>' });
  t.after(() => morph.close());
  const mcp = await bridgeWith([]);
  t.after(() => mcp.close());
  assert.equal((await mcp.tool('get_url')).title, 'Found me');
});

test('with two running, it refuses to guess and lists them; --instance picks one', { timeout: 40000 }, async (t) => {
  const a = await launchMorph({ ownProfile: true, socket: true, url: 'data:text/html,<title>A</title>' });
  t.after(() => a.close());
  const b = await launchMorph({ ownProfile: true, socket: true, url: 'data:text/html,<title>B</title>' });
  t.after(() => b.close());
  const r = await runBridge([]);
  assert.notEqual(r.code, 0);
  assert.match(r.stderr, /2 Morph instances are running/);
  assert.match(r.stderr, new RegExp(String(a.proc.pid)));
  assert.match(r.stderr, new RegExp(String(b.proc.pid)));
  assert.match(r.stderr, /--instance/);
  const mcp = await bridgeWith(['--instance', String(b.proc.pid)]);
  t.after(() => mcp.close());
  assert.equal((await mcp.tool('get_url')).title, 'B');
});

test('with none running, it says how to start one', async () => {
  const r = await runBridge([]);
  assert.notEqual(r.code, 0);
  assert.match(r.stderr, /no running Morph.*--launch/s);
});

test('--launch starts a private Morph that dies with the bridge', { timeout: 40000 }, async (t) => {
  const mcp = await bridgeWith(['--launch', '--', '--url=data:text/html,<title>Launched</title>'], { env: { MORPH_BIN: morphBinary() } });
  let closed = false;
  t.after(() => { if (!closed) return mcp.close(); });
  assert.equal((await mcp.tool('get_url')).title, 'Launched');
  const pid = Number(mcp.stderr().match(/launched Morph pid (\d+)/)?.[1]);
  assert.ok(pid > 0, `no pid in bridge stderr: ${mcp.stderr()}`);
  assert.ok(isAlive(pid));
  await mcp.close(); // stdin EOF -> bridge exits -> lifeline EOF -> Morph exits
  closed = true;
  for (let i = 0; i < 60 && isAlive(pid); i++) await new Promise((r) => setTimeout(r, 250));
  assert.equal(isAlive(pid), false, `launched Morph ${pid} outlived the bridge`);
});

test('a socket served by another process (squatter) is refused', { timeout: 20000 }, async (t) => {
  // A fake "Morph": the discovery file names a live pid that isn't the
  // process actually serving the socket (this test runner is).
  const sock = join(RUNTIME_DIR, 'squat.sock');
  const server = createServer((c) => { c.on('error', () => {}); c.end('{"morph.auth":"ok"}\n'); });
  await new Promise((r) => server.listen(sock, r));
  t.after(() => server.close());
  const fake = join(RUNTIME_DIR, 'squatter.json');
  writeFileSync(fake, JSON.stringify({ pid: process.ppid, socket: sock, token: 'a'.repeat(64) }), { mode: 0o600 });
  t.after(() => rmSync(fake, { force: true }));
  const r = await runBridge(['--instance', fake]);
  assert.notEqual(r.code, 0);
  assert.match(r.stderr, new RegExp(`served by pid ${process.pid}, not Morph pid ${process.ppid}`));
});

test('--launch reports a Morph that dies during startup at once, not after 30 s', { timeout: 20000 }, async () => {
  const t0 = Date.now();
  const r = await runBridge(['--launch', '--', '--shutdown-deadline-ms=nonsense'], { env: { MORPH_BIN: morphBinary() } });
  assert.notEqual(r.code, 0);
  assert.match(r.stderr, /exited during startup/);
  assert.ok(Date.now() - t0 < 10000, `took ${Date.now() - t0} ms`);
});

test('discovery files that are not private are ignored', async (t) => {
  const loose = join(RUNTIME_DIR, '4242.json');
  writeFileSync(loose, JSON.stringify({ pid: process.pid, socket: '/x', token: 'y' }), { mode: 0o644 });
  t.after(() => rmSync(loose, { force: true }));
  const r = await runBridge(['--instance', loose]);
  assert.notEqual(r.code, 0);
  assert.match(r.stderr, /not a private file owned by you/);
});
