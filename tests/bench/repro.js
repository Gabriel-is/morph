import { launchMorph, serveFixtures, connectBridge } from '../lib/harness.js';
const site = await serveFixtures();
const morph = await launchMorph({ url: site.url('anchors.html') });
const mcp = await connectBridge(morph);
const call = async (n, a) => { const t = Date.now(); const r = await mcp.client.callTool({ name: n, arguments: a }); return `${n} ${JSON.stringify(a)} ${Date.now() - t}ms err=${!!r.isError} :: ${r.content[0].text.split('\n')[0]}`; };
const s = (await mcp.tool('snapshot')).snapshot; console.log(s);
const ref = (re) => s.split('\n').find((l) => re.test(l)).match(/ref=(e\d+)/)[1];
console.log(await call('click', { ref: ref(/Jump to pricing/) }));
console.log(await call('navigate', { url: site.url('anchors.html#top') }));
// stale ref aliasing: shop has many refs; then go to form (fewer) via navigate
await mcp.tool('navigate', { url: site.url('shop.html') });
const shop = (await mcp.tool('snapshot')).snapshot;
const e3 = shop.split('\n').find((l) => / ref=e3$/.test(l));
await mcp.tool('navigate', { url: site.url('form.html') });
console.log('old shop e3 was:', e3.trim(), '\n', await call('click', { ref: 'e3' }));
await mcp.close(); await morph.close(); await site.close();
