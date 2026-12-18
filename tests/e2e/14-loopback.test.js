// Security bite 5: no Chromium debugging port, ever. `--cdp-loopback` serves
// the CDP hub on 127.0.0.1 for Playwright, behind the per-launch bearer token,
// with Host and Origin checks. `--cdp-port` fails loudly.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { request } from 'node:http';
import { createConnection } from 'node:net';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { chromium } from 'playwright-core';
import { launchMorph, serveFixtures, connectBridge, morphBinary, RUNTIME_DIR } from '../lib/harness.js';

const tcpListeners = (pid) => {
  try { return execFileSync('lsof', ['-nP', '-a', '-p', String(pid), '-iTCP', '-sTCP:LISTEN']).toString().trim().split('\n').slice(1).filter(Boolean); }
  catch { return []; }
};

/** Try a WebSocket upgrade with these headers; resolves to the HTTP status (101 = accepted). */
function upgrade(wsEndpoint, headers) {
  const u = new URL(wsEndpoint);
  return new Promise((resolve, reject) => {
    const req = request({
      host: '127.0.0.1', port: u.port, path: u.pathname,
      headers: { Connection: 'Upgrade', Upgrade: 'websocket', 'Sec-WebSocket-Version': '13', 'Sec-WebSocket-Key': 'dGhlIHNhbXBsZSBub25jZQ==', ...headers },
    });
    req.on('upgrade', (res, sock) => { sock.destroy(); resolve(res.statusCode); });
    req.on('response', (res) => { res.resume(); resolve(res.statusCode); });
    req.on('error', reject);
    req.end();
  });
}

async function setup(t, opts = {}) {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('hello.html'), loopback: true, ...opts });
  t.after(() => morph.close());
  return { site, morph };
}

test('--cdp-port is refused with a pointer to the replacements', () => {
  const r = spawnSync(morphBinary(), ['--cdp-port=9222'], { env: { ...process.env, MORPH_RUNTIME_DIR: RUNTIME_DIR }, timeout: 15000 });
  assert.equal(r.status, 2);
  const err = r.stderr.toString();
  assert.match(err, /--cdp-port was removed/);
  assert.match(err, /--cdp-loopback/);
  assert.match(err, /morph-mcp/);
});

test('without --cdp-loopback the discovery file has no loopback URL', async (t) => {
  const morph = await launchMorph({ ownProfile: true });
  t.after(() => morph.close());
  assert.equal(morph.wsEndpoint, null);
  assert.deepEqual(tcpListeners(morph.proc.pid), []);
  assert.match(morph.log(), /cdp: socket only, no TCP/);
});

test('loopback listens on 127.0.0.1 only and is published in the discovery file', async (t) => {
  const { morph } = await setup(t);
  const d = JSON.parse(readFileSync(join(RUNTIME_DIR, `${morph.proc.pid}.json`), 'utf8'));
  assert.match(d.loopback, /^ws:\/\/127\.0\.0\.1:\d+\/devtools\/browser$/);
  const port = new URL(d.loopback).port;
  const listeners = tcpListeners(morph.proc.pid);
  assert.equal(listeners.length, 1, `expected only the loopback listener, got:\n${listeners.join('\n')}`);
  assert.match(listeners[0], new RegExp(`127\\.0\\.0\\.1:${port} \\(LISTEN\\)`));
  assert.doesNotMatch(morph.log(), /DevTools listening on ws:/);
  assert.doesNotMatch(morph.log(), new RegExp(d.token), 'token must never be logged');
});

test('Playwright with the bearer token drives the page', async (t) => {
  const { morph, site } = await setup(t);
  const browser = await morph.connectPlaywright();
  t.after(() => browser.close());
  const page = browser.contexts().flatMap((c) => c.pages()).find((p) => p.url() === site.url('hello.html'));
  assert.ok(page, 'fixture page not found');
  assert.equal(await page.title(), 'Morph Fixture: Hello');
});

test('Playwright without the token, or with a wrong one, is refused', async (t) => {
  const { morph } = await setup(t);
  await assert.rejects(chromium.connectOverCDP(morph.wsEndpoint, { timeout: 5000 }), /401|Unexpected server response|auth/i);
  await assert.rejects(chromium.connectOverCDP(morph.wsEndpoint, { timeout: 5000, headers: { Authorization: `Bearer ${'0'.repeat(64)}` } }), /401|Unexpected server response/i);
});

test('the upgrade checks Host, Origin and the token', async (t) => {
  const { morph } = await setup(t);
  const port = new URL(morph.wsEndpoint).port;
  const auth = morph.headers;
  assert.equal(await upgrade(morph.wsEndpoint, { ...auth, Host: `127.0.0.1:${port}` }), 101);
  assert.equal(await upgrade(morph.wsEndpoint, { ...auth, Host: `localhost:${port}` }), 101);
  assert.equal(await upgrade(morph.wsEndpoint, { Host: `127.0.0.1:${port}` }), 401, 'no token');
  assert.equal(await upgrade(morph.wsEndpoint, { Host: `127.0.0.1:${port}`, Authorization: 'Bearer nope' }), 401, 'bad token');
  assert.equal(await upgrade(morph.wsEndpoint, { ...auth, Host: `evil.test:${port}` }), 403, 'DNS-rebinding Host');
  assert.equal(await upgrade(morph.wsEndpoint, { ...auth, Host: `127.0.0.1:${port}`, Origin: 'https://evil.test' }), 403, 'web page Origin');
  assert.equal(await upgrade(morph.wsEndpoint, { ...auth, Host: `127.0.0.1:${port}`, Origin: 'null' }), 403, 'opaque Origin');
});

test('there is no HTTP endpoint: /json/version is refused even with the token', async (t) => {
  const { morph } = await setup(t);
  const port = new URL(morph.wsEndpoint).port;
  const status = await new Promise((resolve) => {
    const req = request({ host: '127.0.0.1', port, path: '/json/version', headers: morph.headers }, (res) => { res.resume(); resolve(res.statusCode); });
    req.on('error', () => resolve('closed'));
    req.end();
  });
  assert.notEqual(status, 200);
});

test('a handshake that never finishes is dropped within the deadline', async (t) => {
  const { morph } = await setup(t);
  const port = Number(new URL(morph.wsEndpoint).port);
  const t0 = Date.now();
  await new Promise((resolve) => {
    const c = createConnection(port, '127.0.0.1');
    c.on('connect', () => c.write('GET /devtools/browser HTTP/1.1\r\nHost: 127.0.0.1\r\n')); // never ends the headers
    c.on('close', resolve);
    c.on('error', () => {});
    setTimeout(() => { c.destroy(); resolve(); }, 8000);
  });
  assert.ok(Date.now() - t0 < 6000, `held for ${Date.now() - t0} ms`);
});

test('Playwright and the bridge at once; after Playwright leaves, new tabs still load', async (t) => {
  const { morph, site } = await setup(t);
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  const browser = await morph.connectPlaywright();
  const page = browser.contexts()[0].pages().find((p) => p.url() === site.url('hello.html'));
  assert.equal(await page.title(), 'Morph Fixture: Hello');
  assert.equal((await mcp.tool('get_url')).title, 'Morph Fixture: Hello');
  // Playwright turns on auto-attach with waitForDebuggerOnStart. Once it is
  // gone, the hub must switch that off, or every new tab would stay paused.
  await browser.close();
  const { token } = morph;
  const c = createConnection(morph.socketPath);
  t.after(() => c.destroy());
  let buf = '';
  const replies = new Map();
  c.on('data', (d) => {
    buf += d;
    for (let nl; (nl = buf.indexOf('\n')) >= 0; buf = buf.slice(nl + 1)) {
      const m = JSON.parse(buf.slice(0, nl));
      if ('id' in m) replies.set(m.id, m);
    }
  });
  const send = async (id, method, params = {}) => {
    c.write(JSON.stringify({ id, method, params }) + '\n');
    for (let i = 0; i < 100 && !replies.has(id); i++) await new Promise((r) => setTimeout(r, 50));
    return replies.get(id);
  };
  await new Promise((r) => c.once('connect', r));
  c.write(JSON.stringify({ 'morph.auth': token }) + '\n');
  await new Promise((r) => setTimeout(r, 200));
  const created = await send(1, 'Target.createTarget', { url: site.url('form.html') });
  const id = created.result.targetId;
  let title = '';
  for (let i = 2; i < 60 && !title.startsWith('Morph Fixture'); i++) {
    const r = await send(i, 'Target.getTargets');
    title = r.result.targetInfos.find((x) => x.targetId === id)?.title ?? '';
    await new Promise((r) => setTimeout(r, 100));
  }
  assert.match(title, /^Morph Fixture/, 'the new tab never loaded (paused waiting for a debugger?)');
});
