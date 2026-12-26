// node lab/tuck-away/discard.js     needs MORPH_BIN
// The other way: Chromium's own "discard", which unloads a tab but keeps its
// place and history. Can Morph's windows do it, and what does it save?
import { createServer } from 'node:http';
import { launchMorph } from '../../tests/lib/harness.js';
import { memory } from './memory.js';
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const N = 5;
// Each tab goes from /1 to /2, scrolls, and says in its title what it still has.
const s = createServer((q, r) => r.writeHead(200, { 'content-type': 'text/html' }).end(`<!doctype html><title>x</title><div style="height:9000px">x</div><script>
  window.big = new Array(5e6).fill(0).map((_, i) => i + .5);
  const tell = () => { document.title = 'at ' + Math.round(scrollY) + ' history ' + history.length + ' discarded ' + document.wasDiscarded; };
  if (location.pathname === '/1') setTimeout(() => { location.href = '/2' + location.search; }, 300);
  else { if (!document.wasDiscarded) setTimeout(() => scrollTo(0, 1500), 300); setInterval(tell, 200); }
</script>`));
await new Promise((r) => s.listen(0, '127.0.0.1', r));
const morph = await launchMorph({ loopback: true, extraArgs: ['--headed', '--test-only-background', '--test-only-approval=allow'] });
try {
  const b = await morph.connectPlaywright();
  const cdp = await b.newBrowserCDPSession();
  const list = b.contexts()[0].pages()[0];
  await list.goto('chrome://discards/');
  const mem = async (what) => { await wait(4000); console.log(what, memory(morph.proc.pid)); };
  const tabs = async () => (await cdp.send('Target.getTargets')).targetInfos.filter((t) => t.url.includes('/2?'));
  await mem('only the list');
  for (let i = 0; i < N; i++) await cdp.send('Target.createTarget', { url: `http://127.0.0.1:${s.address().port}/1?${i}` });
  await mem(`${N} tabs`);
  console.log((await tabs()).map((t) => t.title));
  await list.bringToFront();
  await wait(1000);
  const pressed = await list.evaluate(async () => {
    const all = (r, out = []) => { for (const e of r.querySelectorAll('*')) { out.push(e); if (e.shadowRoot) all(e.shadowRoot, out); } return out; };
    let n = 0;
    for (let i = 0; i < 5; i++) {
      const row = all(document).find((e) => e.tagName === 'TR' && e.textContent.includes(`/2?${i}`));
      if (!row) break;
      const go = all(row).concat(all(row.shadowRoot ?? row)).find((e) => /^\[Urgent Discard\]$/.test(e.textContent.trim()) && !e.children.length);
      go?.click(); n += go ? 1 : 0;
      await new Promise((r) => setTimeout(r, 1500));
    }
    return n;
  });
  await mem(`${pressed} discarded`);
  const left = await tabs();
  console.log(left.length, 'still listed as tabs');
  for (const t of left) await cdp.send('Target.activateTarget', { targetId: t.targetId }).then(() => wait(1500), (e) => console.log(e.message));
  console.log('opened again:', (await tabs()).map((t) => t.title));
} finally { await morph.close(); s.close(); }
