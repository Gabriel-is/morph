// Things pages do on an ordinary day that must not take Morph down with them.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { launchMorph, serveFixtures, connectBridge } from '../lib/harness.js';

const within = (what, promise, ms = 8000) => {
  let timer;
  const late = new Promise((_, no) => { timer = setTimeout(() => no(new Error(`${what}: nothing after ${ms} ms`)), ms); });
  return Promise.race([promise, late]).finally(() => clearTimeout(timer));
};

test('off-screen, window.print() returns and the page goes on; saving a PDF still works', async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('hello.html'), loopback: true });
  t.after(() => morph.close());
  const pw = await morph.connectPlaywright();
  const page = pw.contexts()[0].pages()[0];
  assert.equal(await within('window.print()', page.evaluate(() => { window.print(); return 'returned'; })), 'returned');
  assert.equal(await within('the page', page.title()), 'Morph Fixture: Hello');
  const pdf = await within('page.pdf()', page.pdf());
  assert.equal(pdf.subarray(0, 5).toString(), '%PDF-');
  await pw.close();
  const { code, forced } = await morph.close();
  assert.deepEqual({ code, forced }, { code: 0, forced: false }, 'quits cleanly');
});

test('a crashed page: the agent is told, and can load it again', async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('hello.html') });
  t.after(() => morph.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  await mcp.tool('snapshot');
  const late = await connectBridge(morph); // first looks at the page once it has crashed
  t.after(() => late.close());
  const renderers = execFileSync('ps', ['-axww', '-o', 'pid=,ppid=,command=']).toString().split('\n')
    .map((l) => l.trim().split(/\s+/))
    .filter(([, ppid, ...rest]) => Number(ppid) === morph.proc.pid && rest.includes('--type=renderer'));
  assert.ok(renderers.length);
  for (const [pid] of renderers) process.kill(Number(pid), 'SIGKILL'); // helpers of the Morph this test started
  for (const [who, agent] of [['an agent already here', mcp], ['an agent that comes later', late]]) {
    const why = await within(`${who}: snapshot`, agent.tool('snapshot').then((r) => JSON.stringify(r), (e) => e.message));
    assert.match(why, /page crashed; use navigate/, who);
  }
  for (const [agent, file] of [[late, 'second.html'], [mcp, 'hello.html']]) {
    await within('navigate', agent.tool('navigate', { url: site.url(file) }));
    assert.match(JSON.stringify(await within('snapshot', agent.tool('snapshot'))), new RegExp(file));
  }
});

const ASKS = `<title>asking</title><script>setTimeout(() => {
  alert('a'); const c = confirm('c'); const p = prompt('p', 'd'); document.title = 'asked ' + c + ' ' + p;
}, 100)</script>`;
const BUTTONS = `<title>buttons</title><button onclick="document.title = 'said ' + confirm('sure?')">Ask</button>
  <script>addEventListener('beforeunload', (e) => e.preventDefault())</script>`;
const data = (html) => `data:text/html,${encodeURIComponent(html)}`;

test('off-screen, a dialog nobody is there to answer does not hold the page', async (t) => {
  const morph = await launchMorph({ url: data(ASKS), loopback: true });
  t.after(() => morph.close());
  await new Promise((r) => setTimeout(r, 1500));
  const pw = await within('Playwright', morph.connectPlaywright());
  t.after(() => pw.close());
  const page = pw.contexts()[0].pages()[0];
  assert.equal(await within('the page', page.title()), 'asked false null');
  // A client that listens gives its own answer.
  page.on('dialog', (d) => d.accept('mine'));
  await within('reload', page.reload());
  await within('its answers', page.waitForFunction(() => document.title === 'asked true mine'));
});

test('off-screen, dialogs are answered for an agent, and it is told', async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: data(BUTTONS) });
  t.after(() => morph.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  const call = (name, args) => within(name, mcp.client.callTool({ name, arguments: args }));
  const ref = async () => /ref=(e\d+)/.exec(JSON.stringify(await call('snapshot', {})))[1];
  const clicked = await call('click', { ref: await ref() });
  assert.match(JSON.stringify(clicked), /asked for confirmation; the answer was no/);
  assert.match(JSON.stringify(await call('get_url', {})), /said false/);
  const left = JSON.stringify(await call('navigate', { url: site.url('hello.html') }));
  assert.match(left, /asked whether to leave it; the answer was yes/);
  assert.match(left, /Morph Fixture: Hello/);
});

test('off-screen, a client that handles dialogs outranks the agent, until it leaves', async (t) => {
  const morph = await launchMorph({ url: data(BUTTONS), loopback: true });
  t.after(() => morph.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  await within('snapshot', mcp.tool('snapshot'));
  const pw = await morph.connectPlaywright();
  const page = pw.contexts()[0].pages()[0];
  let opened;
  page.on('dialog', async (d) => { opened?.(); if (!opened) { await new Promise((r) => setTimeout(r, 300)); await d.accept(); } });
  await within('the click', page.click('button'));
  assert.equal(await page.title(), 'said true', "Playwright's answer, not Morph's");
  const told = await within('get_url', mcp.client.callTool({ name: 'get_url', arguments: {} }));
  assert.match(JSON.stringify(told), /asked for confirmation; the answer was yes/);
  // It leaves with a dialog open: the page mustn't wait for it.
  const open = new Promise((r) => { opened = r; });
  page.click('button').catch(() => {});
  await within('the dialog', open);
  await pw.close();
  assert.match(JSON.stringify(await within('snapshot', mcp.tool('snapshot'))), /said false/);
});
