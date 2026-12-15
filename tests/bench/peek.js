// Print compact snapshots of fixture pages (dev aid): node bench/peek.js form.html [mode]
import { launchMorph, serveFixtures, connectBridge } from '../lib/harness.js';
const site = await serveFixtures();
const morph = await launchMorph({ url: site.url(process.argv[2] ?? 'form.html') });
const mcp = await connectBridge(morph);
const r = await mcp.client.callTool({ name: 'snapshot', arguments: process.argv[3] ? { mode: process.argv[3] } : {} });
console.log(r.content[0].text);
await mcp.close(); await morph.close(); await site.close();
