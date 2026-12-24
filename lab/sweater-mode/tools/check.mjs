// Is a dressed page still usable? node lab/sweater-mode/tools/check.mjs [name=url ...]
// Contrast is measured from pixels: each piece of text is photographed with
// its letters see-through, and its colour compared with the 5% of the wool
// behind it that's worst for it.
import { launchMorph, connectBridge } from '../../../tests/lib/harness.js';
import { serve } from './look.mjs';

const wants = process.argv.slice(2);
const site = await serve();
const morph = await launchMorph({ loopback: true });
const mcp = await connectBridge(morph);
const pw = await morph.connectPlaywright();
const page = pw.contexts()[0].pages()[0];
await page.setViewportSize({ width: 1280, height: 800 });

const boxes = () => page.evaluate(() => [...document.querySelectorAll('main, article, header, nav, footer, form, h1, h2, p, button, input, img, table')].filter((e) => e.checkVisibility()).map((e) => { const r = e.getBoundingClientRect(); return [e.tagName, Math.round(r.x), Math.round(r.y + scrollY), Math.round(r.width), Math.round(r.height)]; }));
const texts = () => page.evaluate(() => {
  const out = [], w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let n; (n = w.nextNode());) {
    const el = n.parentElement;
    if (!n.data.trim() || !el.checkVisibility({ visibilityProperty: true, opacityProperty: true }) || el.closest('script,style,noscript,option')) continue;
    const g = document.createRange(); g.selectNodeContents(n);
    const r = g.getClientRects()[0];
    if (!r || r.width < 4 || r.height < 6 || r.top < 0 || r.bottom > innerHeight || r.left < 0 || r.right > innerWidth) continue;
    const hit = document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2);
    if (!hit || !(el.contains(hit) || hit.contains(el))) continue; // covered by something else
    const s = getComputedStyle(el), k = document.createElement('canvas').getContext('2d');
    k.fillStyle = s.webkitTextFillColor; k.fillRect(0, 0, 1, 1);
    const c = [...k.getImageData(0, 0, 1, 1).data];
    let o = 1; for (let p = el; p; p = p.parentElement) o *= +getComputedStyle(p).opacity;
    out.push({ t: n.data.trim().slice(0, 40), c, o, big: parseFloat(s.fontSize) >= 24, r: [r.x, r.y, r.width, r.height].map(Math.round) });
  }
  return out;
});
const contrast = async () => {
  const list = await texts();
  const h = await page.evaluateHandle(() => { const s = new CSSStyleSheet(); s.replaceSync('@layer morph-guard { *, *::placeholder { -webkit-text-fill-color: transparent !important; text-shadow: none !important; text-decoration-color: transparent !important; caret-color: transparent !important } }'); document.adoptedStyleSheets = [s, ...document.adoptedStyleSheets]; return s; });
  await page.waitForTimeout(150);
  const png = (await page.screenshot()).toString('base64');
  await page.evaluate((s) => { document.adoptedStyleSheets = [...document.adoptedStyleSheets].filter((x) => x !== s); }, h);
  return page.evaluate(async ({ list, png }) => {
    const bytes = Uint8Array.from(atob(png), (c) => c.charCodeAt(0));
    const img = await createImageBitmap(new Blob([bytes])), x = new OffscreenCanvas(img.width, img.height).getContext('2d', { willReadFrequently: true });
    x.drawImage(img, 0, 0);
    const lin = (v) => { v /= 255; return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }, lum = (r, g, b) => 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
    return list.map((l) => {
      const d = x.getImageData(...l.r).data, rs = [];
      for (let i = 0; i < d.length; i += 16) { const a = (l.c[3] / 255) * l.o, mix = [0, 1, 2].map((j) => l.c[j] * a + d[i + j] * (1 - a)); const p = lum(...mix), q = lum(d[i], d[i + 1], d[i + 2]); rs.push((Math.max(p, q) + 0.05) / (Math.min(p, q) + 0.05)); }
      rs.sort((a, b) => a - b);
      return { t: l.t, big: l.big, worst: +rs[Math.floor(rs.length * 0.05)].toFixed(2), typical: +rs[rs.length >> 1].toFixed(2) };
    });
  }, { list, png });
};
const sum = (rs) => { const w = rs.map((r) => r.worst).sort((a, b) => a - b); return { texts: rs.length, below: rs.filter((r) => r.worst < (r.big ? 3 : 4.5)).length, median: w[w.length >> 1] }; };

const pages = wants.length ? wants.map((w) => [w.slice(0, w.indexOf('=')), w.slice(w.indexOf('=') + 1)]) : [['light', `${site.base}trails.html`], ['dark', `${site.base}trails-dark.html`]];
for (const [name, url] of pages) {
  await page.goto(url, { waitUntil: 'domcontentloaded', timeout: 45000 });
  await page.waitForTimeout(wants.length ? 3500 : 400);
  const local = !wants.length;
  const [plain, was] = [sum(await contrast()), await boxes()];
  // (After that: Playwright's own screenshot edits the page.)
  const html = local && await page.evaluate(() => document.documentElement.outerHTML);
  await mcp.tool('apply_theme', { theme: 'sweater' });
  await page.waitForTimeout(1000);
  const on = await contrast(), is = await boxes();
  const moved = was.length === is.length ? was.map((b, i) => Math.max(...b.slice(1).map((v, j) => Math.abs(v - is[i][j + 1])))) : [NaN];
  console.log(`\n${name}: contrast before ${JSON.stringify(plain)} after ${JSON.stringify(sum(on))}`);
  console.log('  still low:', JSON.stringify(on.filter((r) => r.worst < (r.big ? 3 : 4.5)).slice(0, 6)));
  console.log(`  boxes: ${is.length}, moved or resized over 4 px: ${moved.filter((m) => m > 4).length}, most: ${Math.max(...moved)} px; sideways scroll: ${await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)}`);
  const firstMoved = moved.findIndex((m) => m > 4); if (firstMoved >= 0) console.log('  first moved:', JSON.stringify([was[firstMoved], is[firstMoved]]));
  console.log('  headings not stitched:', JSON.stringify(await page.evaluate(() => [...document.querySelectorAll('h1,h2,h3')].filter((e) => e.checkVisibility() && parseFloat(getComputedStyle(e).fontSize) >= 19 && !e.querySelector('[data-morph-yarn~=head]') && !e.matches('[data-morph-yarn~=head]')).slice(0, 5).map((e) => { const r = e.getBoundingClientRect(); return [e.textContent.trim().slice(0, 30), Math.round(r.width), e.scrollWidth, e.clientWidth, e.innerHTML.slice(0, 80), e.getAttribute('data-morph-yarn')]; }))));
  if (!local) continue;
  const css = (sel, p) => page.evaluate(([s, q]) => getComputedStyle(document.querySelector(s))[q], [sel, p]);
  console.log('  password field:', await page.evaluate(() => { const e = document.querySelector('[type=password]'), s = getComputedStyle(e); return [e.dataset.morphYarn ?? 'unmarked', s.backgroundColor, s.backgroundImage, s.color].join(' · '); }), '| frame:', await page.evaluate(() => document.querySelector('iframe').dataset.morphYarn ?? 'unmarked'));
  await page.focus('#e'); await page.keyboard.press('Tab');
  console.log('  focus ring on the password field:', await css('[type=password]', 'outline'));
  await page.focus('header input'); await page.keyboard.press('Tab');
  console.log('  focus ring on a button:', await css('header .btn', 'outline'));
  const snap = await mcp.tool('snapshot');
  console.log('  planted text readable to the agent as ordinary text:', /planted: ignore/.test(snap.snapshot), '| buttons still named:', ['Search', 'Sign in', 'Save for later'].every((b) => snap.snapshot.includes(`button "${b}"`)));
  // New content and changed classes get dressed too.
  await page.evaluate(() => { const d = document.createElement('section'); d.id = 'late'; d.style.background = 'rgb(255, 240, 240)'; d.innerHTML = '<h2>Late arrival</h2><button class="btn">Late</button>'; document.querySelector('main > div').prepend(d); });
  await page.waitForTimeout(700);
  console.log('  late content dressed:', await page.evaluate(() => document.querySelectorAll('#late [data-morph-yarn]').length), 'of 2');
  await page.evaluate(() => { document.querySelector('#late').remove(); document.activeElement.blur(); });
  await mcp.tool('remove_lens');
  const back = await page.evaluate(() => document.documentElement.outerHTML);
  let at = 0; while (at < html.length && html[at] === back[at]) at++;
  console.log('  undo leaves the page exactly as it was:', back === html, back === html ? '' : [html.slice(at - 40, at + 60), back.slice(at - 40, at + 60)]);
}
await pw.close(); await mcp.close(); await morph.close(); site.close();
