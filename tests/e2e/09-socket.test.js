// Security design S2, bite (a): the bridge drives Morph over a private unix
// socket, with no TCP debugging port at all.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdtempSync, readdirSync, readFileSync, rmSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createConnection } from 'node:net';
import { launchMorph, serveFixtures, connectBridge, RUNTIME_DIR } from '../lib/harness.js';

async function setup(t, page = 'form.html') {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url(page) });
  t.after(() => morph.close());
  return { site, morph };
}
const tcpListeners = (pid) => {
  try { return execFileSync('lsof', ['-nP', '-a', '-p', String(pid), '-iTCP', '-sTCP:LISTEN']).toString().trim().split('\n').slice(1).filter(Boolean); }
  catch { return []; } // lsof exits 1 when nothing matches
};
const ref = (s, re) => s.split('\n').find((l) => re.test(l)).match(/ref=(e\d+)/)[1];

test('no TCP port is open, and the socket is owner-only', async (t) => {
  const { morph } = await setup(t, 'hello.html');
  assert.deepEqual(tcpListeners(morph.proc.pid), [], 'browser process must not listen on TCP');
  assert.equal(statSync(morph.socketPath).mode & 0o777, 0o600);
  assert.doesNotMatch(morph.log(), /DevTools listening on ws:/);
  assert.match(morph.log(), /CDP on unix socket .*\.sock \(no TCP port\)/);
});

test('the bridge fills and submits the form over the socket', async (t) => {
  const { morph, site } = await setup(t);
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  const { snapshot } = await mcp.tool('snapshot');
  await mcp.tool('type', { ref: ref(snapshot, /textbox "Full name"/), text: 'Ada Lovelace' });
  await mcp.tool('type', { ref: ref(snapshot, /textbox "Email"/), text: 'ada@example.test' });
  await mcp.tool('click', { ref: ref(snapshot, /checkbox "I agree/) });
  const done = await mcp.tool('click', { ref: ref(snapshot, /button "Create account"/) });
  assert.equal(done.navigated, true);
  assert.equal(site.posts[0].body.get('name'), 'Ada Lovelace');
});

/** A raw authenticated client on the unix socket: send(msg) -> reply by its own id. */
async function rawClient(socketPath, token) {
  const c = createConnection(socketPath);
  let buf = '';
  const waiters = new Map();
  const events = [];
  c.on('data', (d) => {
    buf += d;
    let nl;
    while ((nl = buf.indexOf('\n')) >= 0) {
      const line = buf.slice(0, nl);
      buf = buf.slice(nl + 1);
      const m = JSON.parse(line);
      if (m['morph.auth']) waiters.get('auth')?.(m);
      else if ('id' in m) waiters.get(m.id)?.(m);
      else events.push(m);
    }
  });
  await new Promise((r) => c.once('connect', r));
  const authed = new Promise((r) => waiters.set('auth', r));
  c.write(JSON.stringify({ 'morph.auth': token }) + '\n');
  assert.equal((await authed)['morph.auth'], 'ok');
  const send = (msg) => new Promise((resolve, reject) => {
    waiters.set(msg.id, resolve);
    setTimeout(() => reject(new Error(`no reply to ${msg.method}`)), 10000);
    c.write(JSON.stringify(msg) + '\n');
  });
  return { send, events, close: () => c.destroy() };
}

test('several authenticated clients share Morph; ids are remapped per client', async (t) => {
  const { morph } = await setup(t, 'hello.html');
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  const { token } = JSON.parse(readFileSync(join(RUNTIME_DIR, `${morph.proc.pid}.json`), 'utf8'));
  const a = await rawClient(morph.socketPath, token);
  const b = await rawClient(morph.socketPath, token);
  t.after(() => { a.close(); b.close(); });
  // Both clients use id 1 at the same time: each must get its own answer, under its own id.
  const [ra, rb] = await Promise.all([
    a.send({ id: 1, method: 'Browser.getVersion' }),
    b.send({ id: 1, method: 'Target.getTargets' }),
  ]);
  assert.equal(ra.id, 1);
  assert.equal(rb.id, 1);
  assert.ok(ra.result?.product, `client A got the wrong reply: ${JSON.stringify(ra)}`);
  assert.ok(Array.isArray(rb.result?.targetInfos), `client B got the wrong reply: ${JSON.stringify(rb)}`);
  // Large and string ids come back exactly as sent.
  const rs = await a.send({ id: 'mine-7', method: 'Browser.getVersion' });
  assert.equal(rs.id, 'mine-7');
  // The bridge, a third client, keeps working alongside them.
  assert.ok((await mcp.tool('get_url')).url);
  // A page session opened by A belongs to A: B never sees its replies or events.
  const target = rb.result.targetInfos.find((x) => x.type === 'page').targetId;
  const { result: { sessionId } } = await a.send({ id: 2, method: 'Target.attachToTarget', params: { targetId: target, flatten: true } });
  const ev = await a.send({ id: 3, method: 'Runtime.evaluate', sessionId, params: { expression: '6 * 7', returnByValue: true } });
  assert.equal(ev.result.result.value, 42);
  await a.send({ id: 4, method: 'Page.enable', sessionId });
  await a.send({ id: 5, method: 'Page.reload', sessionId });
  await new Promise((r) => setTimeout(r, 1000));
  assert.ok(a.events.some((e) => e.sessionId === sessionId), 'A gets its own session events');
  assert.ok(!b.events.some((e) => e.sessionId === sessionId), 'B must not see A\'s session events');
});

test('a second Morph on the same --cdp-socket path leaves the first one alone', async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'morph-test-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const path = join(dir, 'morph.sock');
  const args = { extraArgs: [`--cdp-socket=${path}`] };
  const first = await launchMorph(args);
  t.after(() => first.close());
  assert.deepEqual(readdirSync(dir), ['morph.sock'], 'no temporary name left behind');
  // The second one never serves, so the harness gives up waiting for it.
  await assert.rejects(launchMorph({ ...args, timeoutMs: 4000 }), /cdp socket disabled: .*morph\.sock is in use/);
  const mcp = await connectBridge(first);
  t.after(() => mcp.close());
  assert.equal((await mcp.tool('get_url')).url, 'about:blank', 'the first Morph still answers');
});

test('a dead socket left at the --cdp-socket path is replaced', async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'morph-test-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const path = join(dir, 'morph.sock');
  // Bound, then its process is gone: the file stays and refuses connections.
  spawnSync(process.execPath, ['-e', `require('net').createServer().listen(${JSON.stringify(path)}, () => process.kill(process.pid, 'SIGKILL'))`]);
  assert.deepEqual(readdirSync(dir), ['morph.sock'], 'the dead socket is there');
  const morph = await launchMorph({ extraArgs: [`--cdp-socket=${path}`] });
  await morph.close();
  assert.deepEqual(readdirSync(dir), [], 'removed on exit');
});
