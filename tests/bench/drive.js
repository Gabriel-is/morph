// Drive a running Morph through morph-mcp: node bench/drive.js
import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { StdioClientTransport } from '@modelcontextprotocol/sdk/client/stdio.js';
const client = new Client({ name: 'drive', version: '0' });
await client.connect(new StdioClientTransport({ command: '../target/debug/morph-mcp', args: ['--cdp', 'http://127.0.0.1:9222'] }));
const pause = (ms) => new Promise((r) => setTimeout(r, ms));
const call = async (name, args = {}) => {
  const r = await client.callTool({ name, arguments: args });
  const text = r.content[0].text;
  console.log(`\n>>> ${name} ${JSON.stringify(args)}\n${text.length > 1400 ? text.slice(0, 1400) + '\n…' : text}`);
  return text;
};
const refOf = (text, re) => (text.split('\n').find((l) => re.test(l)) ?? '').match(/ref=(e\d+)/)?.[1];

let s = await call('snapshot');
await pause(1500);
await call('click', { ref: refOf(s, /link "Learn more"/) });
await pause(2500);
s = await call('navigate', { url: 'https://en.wikipedia.org/wiki/Main_Page', observe: 'none' });
s = await call('snapshot', { mode: 'interactive' });
const search = refOf(s, /searchbox "Search Wikipedia"/) ?? refOf(s, /searchbox/);
await pause(1500);
await call('type', { ref: search, text: 'Chromium Embedded Framework', submit: true });
await pause(2500);
s = await call('snapshot');
await client.close();
