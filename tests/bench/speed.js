import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { StdioClientTransport } from '@modelcontextprotocol/sdk/client/stdio.js';
import { chromium } from 'playwright-core';
const t = async (f) => { const s = performance.now(); const r = await f(); return [Math.round(performance.now() - s), r]; };
const client = new Client({ name: 'speed', version: '0' });
await client.connect(new StdioClientTransport({ command: '../target/debug/morph-mcp', args: ['--cdp', 'http://127.0.0.1:9222'], stderr: 'ignore' }));
const call = (name, args = {}) => client.callTool({ name, arguments: args }).then((r) => r.content[0].text);
const refOf = (x, re) => (x.split('\n').find((l) => re.test(l)) ?? '').match(/ref=(e\d+)/)?.[1];
const drive = [];
for (let i = 0; i < 3; i++) {
  const [a] = await t(() => call('navigate', { url: 'https://en.wikipedia.org/wiki/Main_Page', observe: 'none' }));
  const [b, s] = await t(() => call('snapshot', { mode: 'interactive' }));
  const [c] = await t(() => call('type', { ref: refOf(s, /searchbox/), text: 'Chromium Embedded Framework', submit: true, observe: 'none' }));
  const [d] = await t(() => call('snapshot'));
  drive.push([a, b, c, d]);
}
await client.close();
const br = await chromium.connectOverCDP('http://127.0.0.1:9222');
const page = br.contexts()[0].pages().find((p) => p.url().includes('wikipedia.org'));
const api = [];
for (let i = 0; i < 3; i++) {
  const [ms] = await t(() => page.evaluate(async () => (await fetch('/api/rest_v1/page/summary/Chromium_Embedded_Framework', { cache: 'no-store' })).json()));
  api.push(ms);
}
await br.close();
for (const [a, b, c, d] of drive) console.log(`drive: navigate ${a}ms + snapshot ${b}ms + type/submit ${c}ms + read snapshot ${d}ms = ${a + b + c + d}ms`);
console.log('api  : summary fetch', api.map((x) => x + 'ms').join(', '));
