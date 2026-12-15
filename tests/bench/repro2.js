import { launchMorph, serveFixtures, connectBridge } from '../lib/harness.js';
const site = await serveFixtures();
const morph = await launchMorph({ url: site.url('anchors.html') });
const mcp = await connectBridge(morph);
const s = (await mcp.tool('snapshot')).snapshot;
const ref = (re) => s.split('\n').find((l) => re.test(l)).match(/ref=(e\d+)/)[1];
for (const re of [/Jump to pricing/, /Push state/, /Go to form/]) {
  const r = await mcp.client.callTool({ name: 'click', arguments: { ref: ref(re) } });
  console.log(re, r.isError, r.content[0].text.split('\n')[0]);
}
await mcp.close(); await morph.close(); await site.close();
