// Task 2: the CDP agent bridge is a working MCP server.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { launchMorph, serveFixtures, connectBridge } from '../lib/harness.js';

test('MCP client lists tools and reads the current URL', async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('hello.html') });
  t.after(() => morph.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());

  assert.equal(mcp.client.getServerVersion()?.name, 'morph');
  const { tools } = await mcp.client.listTools();
  const names = tools.map((x) => x.name);
  assert.ok(names.includes('get_url'), `tools: ${names}`);
  assert.ok(names.includes('navigate'), `tools: ${names}`);

  const info = await mcp.tool('get_url');
  assert.equal(info.url, site.url('hello.html'));
  assert.equal(info.title, 'Morph Fixture: Hello');
});

test('navigate loads a new page and get_url follows it', async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('hello.html') });
  t.after(() => morph.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());

  const nav = await mcp.tool('navigate', { url: site.url('second.html') });
  assert.equal(nav.url, site.url('second.html'));
  assert.equal((await mcp.tool('get_url')).title, 'Morph Fixture: Second');

  const r = await mcp.client.callTool({ name: 'navigate', arguments: {} });
  assert.equal(r.isError, true, 'missing url should be a tool error');
});
