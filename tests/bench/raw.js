import { launchMorph, serveFixtures } from '../lib/harness.js';
const site = await serveFixtures();
const morph = await launchMorph({ loopback: true, url: site.url(process.argv[2] ?? 'form.html') });
const b = await morph.connectPlaywright();
const page = b.contexts()[0].pages().find((p) => p.url().startsWith(site.base));
const s = await page.context().newCDPSession(page);
const { nodes } = await s.send('Accessibility.getFullAXTree');
for (const n of nodes) if (['textbox', 'LabelText', 'caption'].includes(n.role?.value) || (n.role?.value==='StaticText' && /Full name|Recent/.test(n.name?.value))) console.log(JSON.stringify({ id: n.nodeId, role: n.role.value, name: n.name?.value, parent: n.parentId, b: n.backendDOMNodeId, src: n.name?.sources?.map((x) => [x.type, x.attribute, x.nativeSource, x.nativeSourceValue?.relatedNodes?.map(r=>r.backendDOMNodeId)]).filter(x=>x[3]||x[1]) }));
await b.close(); await morph.close().catch(()=>{}); await site.close();
