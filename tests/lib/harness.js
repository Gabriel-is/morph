// Test harness: serves fixtures over HTTP and launches the Morph shell.
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { createServer as createTlsServer } from 'node:https';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync as fsRmSync, existsSync } from 'node:fs';

/** Best-effort profile cleanup: a killed shell's helpers can keep writing for a
 * while (slow CI runners especially), which must not fail the test itself. */
function rmSync(path, opts) {
  try {
    fsRmSync(path, opts);
  } catch (e) {
    console.warn(`morph-tests: could not remove ${path}: ${e.code ?? e.message}`);
  }
}
import { tmpdir } from 'node:os';
import { join, dirname, extname, normalize } from 'node:path';
import { fileURLToPath } from 'node:url';

/** Name a step that stalls. One test once waited 10 minutes for something that
 * never came (2026-12-24, 1 run in about 100), with nothing to say what. */
function named(step, promise) {
  const t = setTimeout(() => console.warn(`morph-tests: still waiting after 60 s: ${step}`), 60000);
  return Promise.resolve(promise).finally(() => clearTimeout(t));
}

export const ROOT =join(dirname(fileURLToPath(import.meta.url)), '..', '..');
export const FIXTURES = join(ROOT, 'tests', 'fixtures');

// Everything this test process puts in the temp folder goes in one folder of
// its own: `tmpdir()` reads TMPDIR on every call, and Morph and its helpers
// inherit it. Short, because Morph's socket path has to fit in 99 bytes.
const TEMP = mkdtempSync(join(tmpdir(), 'morph-t-'));
process.env.TMPDIR = TEMP;
// A second process removes it. This one may be killed, and Morph's helpers can
// write to a deleted profile for a moment after Morph is gone. It notices the
// end of this process by its stdin closing, then deletes until nothing comes
// back. Detached: stopping a test run stops the whole process group.
const REAPER = `
  const { existsSync, rmSync } = require('node:fs');
  const dir = process.argv[1];
  process.stdin.resume().on('error', () => {}).on('close', async () => {
    for (let i = 0, quiet = 0; i < 60 && quiet < 10; i++) {
      quiet = existsSync(dir) ? 0 : quiet + 1;
      try { rmSync(dir, { recursive: true, force: true }); } catch {}
      await new Promise((r) => setTimeout(r, 500));
    }
  });
`;
const reaper = spawn(process.execPath, ['-e', REAPER, TEMP], { detached: true, cwd: '/', stdio: ['pipe', 'ignore', 'ignore'] });
reaper.stdin.on('error', () => {});
reaper.unref();
reaper.stdin.unref();

// Morph's runtime dir (discovery files) for this test run, so tests never
// touch the real ~/Library/Application Support/Morph/run.
// Always a fresh temp dir the harness owns; an exported MORPH_RUNTIME_DIR is
// ignored on purpose, so tests can never touch (or delete) a real one.
export const RUNTIME_DIR = mkdtempSync(join(tmpdir(), 'morph-run-'));
process.env.MORPH_RUNTIME_DIR = RUNTIME_DIR;
// Same for Morph's config dir (remembered "Allow" answers, security S1).
export const CONFIG_DIR = mkdtempSync(join(tmpdir(), 'morph-config-'));
process.env.MORPH_CONFIG_DIR = CONFIG_DIR;

// No test shows a window or takes the focus, however it starts Morph.
// MORPH_TEST_SHOW=1 shows them, to see what a test does.
process.env.MORPH_TEST_BACKGROUND = '1';

/** `count(pid)`: the windows a process has (macOS). `count(pid, true)`: those a
 * person can see. Pid 0 is everyone's. */
export function windowCounter(t) {
  const dir = mkdtempSync(join(tmpdir(), 'morph-windows-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const bin = join(dir, 'windows');
  execFileSync('cc', ['-o', bin, join(ROOT, 'tests/lib/windows.c'), '-framework', 'CoreGraphics', '-framework', 'CoreFoundation']);
  return (pid, seen = false) => Number(execFileSync(bin, [String(pid), ...(seen ? ['seen'] : [])]));
}

export function morphBinary() {
  if (process.env.MORPH_BIN) return process.env.MORPH_BIN;
  const mac = join(ROOT, 'target/bundle/morph.app/Contents/MacOS/morph');
  const linux = join(ROOT, 'target/bundle/morph/morph');
  for (const p of [mac, linux]) if (existsSync(p)) return p;
  throw new Error('Morph bundle not found; run `cargo run -p morph-bundle` first');
}

const TYPES = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript', '.css': 'text/css' };

/** A throwaway self-signed certificate (never committed). */
function selfSigned() {
  const dir = mkdtempSync(join(tmpdir(), 'morph-tls-'));
  const [key, cert] = ['key', 'cert'].map((n) => join(dir, `${n}.pem`));
  try {
    execFileSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '2', '-subj', '/CN=morph.test', '-keyout', key, '-out', cert], { stdio: 'pipe' });
    return { key: readFileSync(key), cert: readFileSync(cert) };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

/** Static server for tests/fixtures on an ephemeral port. Records POST bodies.
 * `tls: true` serves HTTPS (launch Morph with --ignore-certificate-errors);
 * needed for HSTS-preloaded hosts, whose http requests never go out. */
export async function serveFixtures({ tls = false } = {}) {
  const posts = [];
  const requests = [];
  const listener = (req, res) => {
    const url = new URL(req.url, 'http://x');
    requests.push({ host: (req.headers.host || '').split(':')[0], path: url.pathname, query: url.search });
    if (req.method === 'POST') {
      let body = '';
      req.on('data', (c) => (body += c));
      req.on('end', () => {
        posts.push({ path: url.pathname, body: new URLSearchParams(body) });
        res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
        res.end('<!doctype html><title>Submitted</title><h1>Thanks</h1>');
      });
      return;
    }
    // /__redirect?to=<url>: a 302 to that URL (like an ad click redirector).
    if (url.pathname === '/__redirect') {
      res.writeHead(302, { location: url.searchParams.get('to') || '/' });
      res.end();
      return;
    }
    // /__cookie?c=<Set-Cookie value>: a response that sets a cookie by header.
    if (url.pathname === '/__cookie') {
      res.writeHead(200, { 'content-type': 'text/plain', 'set-cookie': url.searchParams.get('c') || '' });
      res.end('ok');
      return;
    }
    const delay = Number(url.searchParams.get('delay') || 0);
    if (delay > 0 && !req.headers['x-morph-delayed']) {
      req.headers['x-morph-delayed'] = '1';
      setTimeout(() => server.emit('request', req, res), delay);
      return;
    }
    const rel = normalize(url.pathname).replace(/^(\.\.[/\\])+/, '');
    const file = join(FIXTURES, rel);
    if (!file.startsWith(FIXTURES) || !existsSync(file)) {
      res.writeHead(404).end('not found');
      return;
    }
    res.writeHead(200, { 'content-type': TYPES[extname(file)] ?? 'application/octet-stream' });
    res.end(readFileSync(file));
  };
  const server = tls ? createTlsServer(selfSigned(), listener) : createServer(listener);
  // WebSocket handshakes are recorded (`ws: true`), then dropped.
  server.on('upgrade', (req, socket) => {
    const url = new URL(req.url, 'http://x');
    requests.push({ host: (req.headers.host || '').split(':')[0], path: url.pathname, query: url.search, ws: true });
    socket.on('error', () => {});
    socket.end();
  });
  await new Promise((r) => server.listen(0, '127.0.0.1', r));
  const base = `http${tls ? 's' : ''}://127.0.0.1:${server.address().port}`;
  const port = server.address().port;
  // `other(p)`: the same server as a different site (localhost), for
  // first- vs third-party tests without DNS.
  const other = (p) => `http${tls ? 's' : ''}://localhost:${port}/${p}`;
  return { base, port, posts, requests, url: (p) => `${base}/${p}`, other, close: () => named('fixture server to close', new Promise((r) => {
    // End keep-alive sockets too. Chromium's helpers can hold them open after
    // Morph exits, and server.close() alone waits for every one of them: on
    // the CI runner that added 60-600 s to each test that loaded pages.
    server.close(r);
    server.closeAllConnections();
  })) };
}

/** Launch Morph off-screen and wait until its CDP hub is serving.
 * CDP is only on Morph's private unix socket, found through its discovery
 * file (<runtime dir>/<pid>.json). `loopback: true` adds `--cdp-loopback`,
 * for Playwright: `morph.connectPlaywright()` connects with the bearer token. */
export async function launchMorph({ url = 'about:blank', timeoutMs = 30000, profileDir, ownProfile = false, extraArgs = [], loopback = false, lifeline = true, realKeychain = false, env = {} } = {}) {
  // ownProfile: let Morph create (and clean up) its own temp profile.
  const profile = ownProfile ? null : (profileDir ?? mkdtempSync(join(tmpdir(), 'morph-test-')));
  const keep = Boolean(profileDir);
  // Never the real Keychain, whatever the profile (security design 5).
  const args = [`--url=${url}`, ...(realKeychain ? [] : ['--insecure-mock-keychain'])];
  if (profile) args.push(`--profile-dir=${profile}`);
  if (loopback) args.push('--cdp-loopback');
  args.push(...extraArgs);
  // Lifeline (security design decision 7): fd 3 is a pipe from this process.
  // If the test runner dies, Morph sees EOF and shuts down: no orphans.
  if (lifeline) args.push('--lifeline-fd=3');
  const proc = spawn(morphBinary(), args, {
    env: { ...process.env, ...env },
    stdio: lifeline ? ['ignore', 'pipe', 'pipe', 'pipe'] : ['ignore', 'pipe', 'pipe'],
  });
  const custom = extraArgs.find((a) => a.startsWith('--cdp-socket='));
  const socketPath = custom ? custom.slice('--cdp-socket='.length) : join(RUNTIME_DIR, `${proc.pid}.sock`);
  let log = '';
  proc.stdout.on('data', (d) => (log += d));
  proc.stderr.on('data', (d) => (log += d));
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    if (proc.exitCode !== null) throw new Error(`morph exited early (${proc.exitCode}):\n${log}`);
    if (log.includes('CDP on unix socket')) break;
    if (Date.now() > deadline) {
      const gone = new Promise((r) => proc.once('exit', r));
      proc.kill('SIGKILL');
      await gone;
      if (profile && !keep) rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
      throw new Error(`CDP never came up on ${socketPath}:\n${log}`);
    }
    await new Promise((r) => setTimeout(r, 200));
  }
  const discovery = JSON.parse(readFileSync(join(RUNTIME_DIR, `${proc.pid}.json`), 'utf8'));
  const { token } = discovery;
  const wsEndpoint = discovery.loopback ?? null;
  const headers = { Authorization: `Bearer ${token}` };
  /** Playwright over the loopback, authenticated (needs `loopback: true`). */
  const connectPlaywright = async () => {
    if (!wsEndpoint) throw new Error('launchMorph({ loopback: true }) is needed for Playwright');
    const { chromium } = await import('playwright-core');
    return chromium.connectOverCDP(wsEndpoint, { headers });
  };
  let forced = false;
  /** Stop Morph with SIGTERM (SIGKILL after 5s); resolves to the exit code. */
  const close = async () => {
    if (proc.exitCode === null && proc.signalCode === null) {
      const exited = new Promise((r) => proc.once('exit', r));
      proc.kill('SIGTERM');
      const t = setTimeout(() => { forced = true; proc.kill('SIGKILL'); }, 15000); // > Morph's own 10 s shutdown deadline
      await named(`Morph (pid ${proc.pid}) to exit`, exited);
      clearTimeout(t);
    }
    // Helpers may still be flushing the profile for a moment after exit.
    if (profile && !keep) rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
    if (log.includes('a hidden test window took the focus')) throw new Error(`Morph took the focus from the person using this Mac:\n${log}`);
    return { code: proc.exitCode, forced };
  };
  return { proc, socketPath, token, wsEndpoint, headers, connectPlaywright, close, log: () => log };
}

export function bridgeBinary() {
  if (process.env.MORPH_MCP_BIN) return process.env.MORPH_MCP_BIN;
  const p = join(ROOT, 'target/debug/morph-mcp');
  if (!existsSync(p)) throw new Error('morph-mcp not built; run `cargo build -p morph-bridge`');
  return p;
}

/** Start morph-mcp against a running Morph and return a connected MCP client. */
export async function connectBridge(morph) {
  const { Client } = await import('@modelcontextprotocol/sdk/client/index.js');
  const { StdioClientTransport } = await import('@modelcontextprotocol/sdk/client/stdio.js');
  const transport = new StdioClientTransport({
    command: bridgeBinary(),
    args: ['--cdp', `unix:${morph.socketPath}`],
    env: { ...process.env, MORPH_RUNTIME_DIR: RUNTIME_DIR },
    stderr: 'pipe',
  });
  const client = new Client({ name: 'morph-tests', version: '0.0.0' });
  await named('the bridge to connect', client.connect(transport));
  /** Call a tool and return its parsed JSON result (throws on tool error). */
  const tool = async (name, args = {}) => {
    const r = await named(`the tool ${name}`, client.callTool({ name, arguments: args }));
    const text = r.content?.[0]?.text ?? '';
    if (r.isError) throw new Error(`${name} failed: ${text}`);
    return r.structuredContent ?? JSON.parse(text);
  };
  return { client, tool, close: () => named('the bridge to close', client.close()) };
}

/** Start morph-mcp with arbitrary args (discovery, --instance, --launch). */
export async function bridgeWith(args, { env = {} } = {}) {
  const { Client } = await import('@modelcontextprotocol/sdk/client/index.js');
  const { StdioClientTransport } = await import('@modelcontextprotocol/sdk/client/stdio.js');
  const transport = new StdioClientTransport({
    command: bridgeBinary(),
    args,
    env: { ...process.env, MORPH_RUNTIME_DIR: RUNTIME_DIR, ...env },
    stderr: 'pipe',
  });
  let stderr = '';
  transport.stderr?.on('data', (d) => (stderr += d));
  const client = new Client({ name: 'morph-tests', version: '0.0.0' });
  await client.connect(transport);
  const tool = async (name, a = {}) => {
    const r = await client.callTool({ name, arguments: a });
    const text = r.content?.[0]?.text ?? '';
    if (r.isError) throw new Error(`${name} failed: ${text}`);
    return r.structuredContent ?? JSON.parse(text);
  };
  return { client, tool, transport, stderr: () => stderr, close: () => client.close() };
}

/** Run morph-mcp to completion (for startup errors); resolves { code, stderr }. */
export function runBridge(args, { env = {}, timeoutMs = 15000 } = {}) {
  return new Promise((resolve) => {
    const p = spawn(bridgeBinary(), args, { env: { ...process.env, MORPH_RUNTIME_DIR: RUNTIME_DIR, ...env }, stdio: ['pipe', 'pipe', 'pipe'] });
    let stderr = '';
    p.stderr.on('data', (d) => (stderr += d));
    p.stdin.on('error', () => {}); // the bridge may exit (correctly) before reading stdin
    const t = setTimeout(() => p.kill('SIGKILL'), timeoutMs);
    p.on('exit', (code) => { clearTimeout(t); resolve({ code, stderr }); });
  });
}
