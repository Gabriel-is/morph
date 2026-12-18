// Security design decision 7 / S3: Morph never outlives its controller.
// Lifeline fd: EOF means the parent is gone, so shut down. Idle exit: a
// background Morph with no client for N seconds quits by itself.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { launchMorph, connectBridge } from '../lib/harness.js';

const exitOf = (proc) => new Promise((r) => proc.once('exit', (code) => r({ code, at: Date.now() })));
const alive = (proc) => proc.exitCode === null && proc.signalCode === null;

test('closing the lifeline shuts Morph down cleanly', { timeout: 20000 }, async () => {
  const morph = await launchMorph({ ownProfile: true });
  const exited = exitOf(morph.proc);
  const t0 = Date.now();
  morph.proc.stdio[3].destroy(); // as if the parent process died
  const { code, at } = await exited;
  assert.equal(code, 0);
  assert.ok(at - t0 < 5000, `took ${at - t0} ms`);
  assert.match(morph.log(), /morph: lifeline closed, shutting down/);
});

test('a background Morph with no client quits after the idle timeout', { timeout: 20000 }, async () => {
  const morph = await launchMorph({ ownProfile: true, lifeline: false, extraArgs: ['--idle-exit=2s'] });
  const { code, at } = await exitOf(morph.proc);
  assert.equal(code, 0);
  assert.match(morph.log(), /morph: idle for 2s with no client, shutting down/);
  assert.ok(at > 0);
});

test('a connected client keeps it alive; disconnecting starts the idle clock', { timeout: 20000 }, async () => {
  const morph = await launchMorph({ ownProfile: true, lifeline: false, extraArgs: ['--idle-exit=2s'] });
  const mcp = await connectBridge(morph);
  await new Promise((r) => setTimeout(r, 3500));
  assert.ok(alive(morph.proc), 'must stay alive while a client is connected');
  await mcp.tool('get_url');
  const exited = exitOf(morph.proc);
  const t0 = Date.now();
  await mcp.close();
  const { code, at } = await exited;
  assert.equal(code, 0);
  assert.ok(at - t0 >= 1500 && at - t0 < 6000, `exited ${at - t0} ms after disconnect`);
});

test('a loopback client (Playwright) also keeps it alive', { timeout: 20000 }, async () => {
  const morph = await launchMorph({ ownProfile: true, loopback: true, lifeline: false, extraArgs: ['--idle-exit=2s'] });
  const browser = await morph.connectPlaywright();
  await new Promise((r) => setTimeout(r, 3500));
  assert.ok(alive(morph.proc), 'must stay alive while Playwright is connected');
  const exited = exitOf(morph.proc);
  const t0 = Date.now();
  await browser.close();
  const { code, at } = await exited;
  assert.equal(code, 0);
  assert.ok(at - t0 >= 1500 && at - t0 < 6000, `exited ${at - t0} ms after disconnect`);
});

test('Morph exits when its controller is killed outright (no orphan)', { timeout: 30000 }, async () => {
  // A throwaway controller launches Morph, then dies by SIGKILL with no cleanup:
  // the lifeline hits EOF *and* Morph's stdout/stderr pipes break at the same time.
  const { spawn } = await import('node:child_process');
  const script = `import('${new URL('../lib/harness.js', import.meta.url).href}').then(async ({ launchMorph }) => {
    const m = await launchMorph({ ownProfile: true });
    process.stdout.write(m.proc.pid + '\\n');
    process.kill(process.pid, 'SIGKILL');
  });`;
  const ctl = spawn(process.execPath, ['-e', script], { stdio: ['ignore', 'pipe', 'ignore'] });
  let out = '';
  ctl.stdout.on('data', (d) => (out += d));
  await new Promise((r) => ctl.once('exit', r));
  const pid = Number(out.trim());
  assert.ok(pid > 0, `controller printed no pid: ${out}`);
  const isAlive = () => { try { process.kill(pid, 0); return true; } catch { return false; } };
  for (let i = 0; i < 60 && isAlive(); i++) await new Promise((r) => setTimeout(r, 250));
  assert.equal(isAlive(), false, `morph ${pid} is still running: orphaned`);
});
