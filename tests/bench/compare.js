// Token cost of the live flow via morph-mcp vs a screenshot-per-step estimate.
import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { StdioClientTransport } from '@modelcontextprotocol/sdk/client/stdio.js';
import { tokens } from '../lib/metrics.js';
const client = new Client({ name: 'cmp', version: '0' });
await client.connect(new StdioClientTransport({ command: '../target/debug/morph-mcp', args: ['--cdp', 'http://127.0.0.1:9222'], stderr: 'ignore' }));
const rows = [];
const call = async (label, name, args = {}) => {
  const r = await client.callTool({ name, arguments: args });
  const t = r.content[0].text; rows.push([label, tokens(t)]); return t;
};
const refOf = (t, re) => (t.split('\n').find((l) => re.test(l)) ?? '').match(/ref=(e\d+)/)?.[1];
await call('navigate example.com', 'navigate', { url: 'https://example.com/', observe: 'none' });
let s = await call('snapshot example.com (full)', 'snapshot');
await call('click "Learn more" → iana (returns new page)', 'click', { ref: refOf(s, /Learn more/) });
await call('navigate wikipedia (observe none)', 'navigate', { url: 'https://en.wikipedia.org/wiki/Main_Page', observe: 'none' });
const wfull = await call('snapshot wikipedia main (full)', 'snapshot');
s = await call('snapshot wikipedia main (interactive)', 'snapshot', { mode: 'interactive' });
await call('type search + Enter (observe none)', 'type', { ref: refOf(s, /searchbox/), text: 'Chromium Embedded Framework', submit: true, observe: 'none' });
await call('snapshot CEF article (full)', 'snapshot');
await call('snapshot CEF article (interactive)', 'snapshot', { mode: 'interactive' });
await client.close();
for (const [l, n] of rows) console.log(String(n).padStart(6), ' ', l);
