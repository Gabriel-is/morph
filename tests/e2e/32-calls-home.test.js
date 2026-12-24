// Tracking bite H6: Morph contacts nobody by itself. Chromium does: with no
// page asking, each launch used to reach www.google.com, update.googleapis.com
// and clients2.google.com. Those requests belong to no page, so the ad blocker
// never sees them. Here everything that isn't local goes through a proxy that
// notes the address and refuses.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { launchMorph, serveFixtures, connectBridge } from '../lib/harness.js';

/** A proxy that lets nothing out; `asked` has every address someone wanted. */
async function refusingProxy(t) {
  const asked = [];
  const proxy = createServer((req, res) => { asked.push(new URL(req.url).host); res.writeHead(502).end(); });
  proxy.on('connect', (req, socket) => { asked.push(req.url); socket.on('error', () => {}); socket.end('HTTP/1.1 502 No\r\n\r\n'); });
  await new Promise((r) => proxy.listen(0, '127.0.0.1', r));
  t.after(() => { proxy.close(); proxy.closeAllConnections(); });
  return { asked, flag: `--proxy-server=127.0.0.1:${proxy.address().port}` };
}

test('a fresh launch on a local page contacts nothing else', async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const proxy = await refusingProxy(t);
  // A caller's own --disable-features must not switch ours back on.
  const morph = await launchMorph({ url: site.url('hello.html'), extraArgs: [proxy.flag, '--disable-features=LensOverlay'] });
  t.after(() => morph.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  // Chromium's own calls came 0.4 to 1.4 s after the start (measured).
  await new Promise((r) => setTimeout(r, 10000));
  assert.equal((await mcp.tool('get_url')).title, 'Morph Fixture: Hello');
  assert.deepEqual(proxy.asked, [], 'addresses contacted with no page asking');

  // Positive control: a page that does ask is seen.
  await mcp.tool('navigate', { url: 'http://asked.morph.test/' }).catch(() => {});
  for (let i = 0; i < 100 && !proxy.asked.length; i++) await new Promise((r) => setTimeout(r, 50));
  assert.ok(proxy.asked.includes('asked.morph.test'), `the proxy saw only ${JSON.stringify(proxy.asked)}`);
});
