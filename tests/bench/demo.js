// Show what an agent sees through a form flow: node bench/demo.js
import { launchMorph, serveFixtures, connectBridge } from '../lib/harness.js';
const site = await serveFixtures();
const morph = await launchMorph({ url: site.url('form.html') });
const mcp = await connectBridge(morph);
const show = async (name, args) => { const r = await mcp.client.callTool({ name, arguments: args }); console.log(`>>> ${name} ${JSON.stringify(args)}\n${r.content[0].text}\n`); return r; };
const s = (await show('snapshot', {})).structuredContent.snapshot;
const ref = (re) => s.split('\n').find((l) => re.test(l)).match(/ref=(e\d+)/)[1];
await show('type', { ref: ref(/"Email"/), text: 'ada@example.test' });
await show('click', { ref: ref(/checkbox/) });
await show('select_option', { ref: ref(/combobox/), option: 'Team' });
await show('click', { ref: ref(/button "Create/) });
await mcp.close(); await morph.close(); await site.close();
