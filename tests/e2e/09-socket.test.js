// Security design S2, bite (a): the bridge drives Morph over a private unix
// socket, with no TCP debugging port at all.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { statSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { createConnection } from 'node:net';
import { launchMorph, serveFixtures, connectBridge, RUNTIME_DIR } from '../lib/harness.js';

async function setup(t, page = 'form.html') {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url(page), socket: true });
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

test('a second client is refused while one is connected', async (t) => {
  const { morph } = await setup(t, 'hello.html');
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  await mcp.tool('get_url');
  const { token } = JSON.parse(readFileSync(join(RUNTIME_DIR, `${morph.proc.pid}.json`), 'utf8'));
  const reply = await new Promise((resolve) => {
    const c = createConnection(morph.socketPath);
    let buf = '';
    // Just listen: the refusal arrives right after connect, then Morph closes.
    // Authenticate with the right token: the refusal must be about the
    // single-controller rule, not about auth.
    c.on('connect', () => c.write(JSON.stringify({ 'morph.auth': token }) + '\n'));
    c.on('data', (d) => (buf += d));
    c.on('close', () => resolve(buf));
    c.on('error', () => {}); // a reset after the refusal is fine; 'close' follows
    setTimeout(() => { c.destroy(); resolve(buf); }, 2000);
  });
  assert.doesNotMatch(reply, /"result"/, 'second client must not get results');
  assert.match(reply, /another client is connected/);
  // The first client still works.
  assert.ok((await mcp.tool('get_url')).url);
});
