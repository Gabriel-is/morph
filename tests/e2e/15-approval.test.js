// Security S1: a visible Morph asks "<client> wants to control Morph. Allow?"
// before a new client takes over. Tests force the prompt on an off-screen
// instance (--approve-clients=ask) and answer it with --test-only-approval.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, mkdtempSync, readFileSync, statSync } from 'node:fs';
import { createConnection } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { chromium } from 'playwright-core';
import { launchMorph, bridgeWith, runBridge, bridgeBinary } from '../lib/harness.js';

const ask = (answer) => ['--approve-clients=ask', `--test-only-approval=${answer}`];
/** A fresh config dir, so remembered answers don't leak between tests. */
const freshConfig = () => mkdtempSync(join(tmpdir(), 'morph-config-'));

async function start(t, answer, { config = freshConfig(), loopback = false } = {}) {
  const morph = await launchMorph({ ownProfile: true, loopback, extraArgs: ask(answer), env: { MORPH_CONFIG_DIR: config } });
  t.after(() => morph.close());
  return { morph, config };
}
const viaSocket = (morph) => ['--cdp', `unix:${morph.socketPath}`];
const withConfig = (config) => ({ env: { MORPH_CONFIG_DIR: config } });

/** Authenticate on the unix socket from *this* process; resolves to the reply line. */
function rawAuth(morph) {
  return new Promise((resolve) => {
    const c = createConnection(morph.socketPath);
    let buf = '';
    c.on('connect', () => c.write(JSON.stringify({ 'morph.auth': morph.token }) + '\n'));
    c.on('data', (d) => {
      buf += d;
      if (buf.includes('\n')) { c.destroy(); resolve(buf.split('\n')[0]); }
    });
    c.on('error', () => resolve(buf));
  });
}

test('off-screen instances never ask', async (t) => {
  const morph = await launchMorph({ ownProfile: true });
  t.after(() => morph.close());
  assert.doesNotMatch(morph.log(), /need approval/);
});

test('a refused client is turned away, told why, and nothing is remembered', async (t) => {
  const { morph, config } = await start(t, 'deny');
  assert.match(morph.log(), /new clients need approval \(test: auto-deny\)/);
  const r = await runBridge(viaSocket(morph), withConfig(config));
  assert.notEqual(r.code, 0, `bridge should fail: ${r.stderr}`);
  assert.match(r.stderr, /waiting for the person at Morph/);
  assert.match(r.stderr, /not allowed/);
  assert.match(morph.log(), /morph-mcp \(pid \d+, run by \S+\) asked to control Morph: refused/);
  assert.equal(existsSync(join(config, 'allowed-clients.json')), false, 'a refusal must not be written to disk');
});

test('an allowed client is remembered across launches (file is 0600)', async (t) => {
  const config = freshConfig();
  {
    const { morph } = await start(t, 'allow', { config });
    const mcp = await bridgeWith(viaSocket(morph), withConfig(config));
    t.after(() => mcp.close());
    assert.ok((await mcp.tool('get_url')).url);
    assert.match(morph.log(), /asked to control Morph: allowed/);
    await mcp.close();
  }
  const file = join(config, 'allowed-clients.json');
  assert.equal(statSync(file).mode & 0o777, 0o600);
  const list = JSON.parse(readFileSync(file, 'utf8'));
  assert.ok(list.some((k) => k.startsWith(`${bridgeBinary()} via `)), `remembered: ${JSON.stringify(list)}`);
  // Next launch answers "deny", but the remembered client is never asked.
  const { morph } = await start(t, 'deny', { config });
  const mcp = await bridgeWith(viaSocket(morph), withConfig(config));
  t.after(() => mcp.close());
  assert.ok((await mcp.tool('get_url')).url);
  assert.doesNotMatch(morph.log(), /asked to control Morph/);
});

test('the process that launched Morph (lifeline holder) is never asked', async (t) => {
  const { morph } = await start(t, 'deny');
  assert.equal(await rawAuth(morph), '{"morph.auth":"ok"}', 'the owner must get straight in');
  assert.doesNotMatch(morph.log(), /asked to control Morph/);
});

test('morph-mcp --launch owns the Morph it starts, even when visible-style asking is on', async (t) => {
  const mcp = await bridgeWith(['--launch', '--', ...ask('deny')], { env: { MORPH_CONFIG_DIR: freshConfig() } });
  t.after(() => mcp.close());
  assert.ok((await mcp.tool('get_url')).url);
});

test('a refused loopback client (Playwright) gets 403', async (t) => {
  const { morph } = await start(t, 'deny', { loopback: true });
  await assert.rejects(
    chromium.connectOverCDP(morph.wsEndpoint, { headers: morph.headers, timeout: 10000 }),
    /403|not allowed|Unexpected server response/,
  );
  assert.match(morph.log(), /a program on the loopback port \(from 127\.0\.0\.1:\d+\) asked to control Morph: refused/);
});

test('an allowed loopback client gets in, but loopback answers are never written to disk', async (t) => {
  const { morph, config } = await start(t, 'allow', { loopback: true });
  const browser = await morph.connectPlaywright();
  t.after(() => browser.close());
  assert.ok(browser.contexts().length > 0);
  assert.equal(existsSync(join(config, 'allowed-clients.json')), false);
});
