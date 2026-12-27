// Draws the theme's three cloths into crates/lens/src/sweater:
//   node lab/fabric/tiles.mjs
// They're greys for `background-blend-mode: hard-light` over any colour: mid
// grey changes nothing, darker is shade, lighter is shine. Prints how much each darkens and lightens at its worst (TILE in
// sweater.js), which is what its text colours are worked out from.
import { createRequire } from 'node:module';
import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
const here = fileURLToPath(new URL('.', import.meta.url));
const { chromium } = createRequire(here + '../../tests/')('playwright-core');
const b = await chromium.launch({ channel: 'chrome', headless: true });
const p = await b.newPage();
await p.addScriptTag({ content: readFileSync(here + 'yarn.js', 'utf8') });
const out = await p.evaluate(async () => {
  const Y = Yarn, G = '#9c9c9c';
  // Knit columns, then a rope of six twisting in a purl gutter.
  const aran = () => {
    const sw = 28, sh = 21, rows = 32, plain = 13, gut = 1.6, rope = 5.4, W = Math.round((plain + gut * 2 + rope) * sw), H = rows * sh;
    const cl = new Y.Cloth(W, H, { wrap: true }).base(Y.tint(Y.rgb(G), 0.5), -sw * 0.35), mid = (plain + gut + rope / 2) * sw;
    for (let r = 0; r < rows; r++) {
      for (let c = 0; c < plain; c++) Y.knit(cl, (c + 0.5) * sw, r * sh, sw, sh, G, { fuzz: 0.3 });
      for (let x = plain * sw + sw / 2; x < W; x += sw * 0.93) Y.purl(cl, x, (r + 0.5) * sh, sw, sh, Y.tint(Y.rgb(G), 0.92), -sw * 0.34);
      const a = (r / rows) * Math.PI * 4;
      for (const side of [0, Math.PI]) {
        const x = mid + Math.sin(a + side) * sw * 1.45, z = Math.cos(a + side) * sw * 0.5, lean = (Math.cos(a + side) * sw * 1.45 * Math.PI * 4) / rows / sh;
        for (const k of [-1, 0, 1]) Y.knit(cl, x + k * sw * 0.74, r * sh, sw * 0.9, sh, G, { z: z + sw * (0.45 - Math.abs(k) * 0.2), lean: -lean, fat: 1.12 });
      }
    }
    return cl.light();
  };
  // Ribbing for bars that hold words: soft gutters, no bumps in them.
  const rib = () => {
    const sw = 22, sh = 17, step = 31, cols = 5, rows = 12, cl = new Y.Cloth(cols * step, rows * sh, { wrap: true }).base(Y.tint(Y.rgb(G), 0.8), -2);
    for (let r = 0; r < rows; r++) for (let c = 0; c < cols; c++) Y.knit(cl, (c + 0.5) * step, r * sh, sw * 1.12, sh, G, { fat: 1.15, fuzz: 0.3 });
    return cl.light();
  };
  const made = { knit: aran(), rib: rib(), fine: Y.fleece({ size: 320, color: G }) };
  const res = {};
  for (const [name, cv] of Object.entries(made)) {
    const g = cv.getContext('2d'), im = g.getImageData(0, 0, cv.width, cv.height), d = im.data, v = [];
    for (let i = 0; i < d.length; i += 4) v.push((d[i] + d[i + 1] + d[i + 2]) / 3);
    const sorted = [...v].sort((a, b) => a - b), at = (q) => sorted[Math.floor(q * (sorted.length - 1))], mean = at(name === 'fine' ? 0.5 : 0.72);
    const dark = [], light = [];
    for (let i = 0; i < v.length; i++) {
      const k = v[i] / mean, j = i * 4;
      const a = k < 1 ? -Math.min(0.86, (1 - k) * { fine: 0.75, rib: 0.55, knit: 1 }[name]) : Math.min(0.5, (k - 1) * 0.95);
      // Shade is a little warm: light bounces between the fibres.
      const g8 = 127.5 * (1 + a);
      d.set(a < 0 ? [g8 + 9 * -a, g8 + 1.5 * -a, g8 - 4 * -a, 255] : [g8, g8 - 2 * a, g8 - 7 * a, 255], j);
      dark.push(Math.max(0, -a)); light.push(Math.max(0, a));
    }
    g.putImageData(im, 0, 0);
    const q = (l) => +[...l].sort((a, b) => a - b)[Math.floor(l.length * 0.95)].toFixed(3);
    const bl = await cv.convertToBlob({ type: 'image/webp', quality: name === 'knit' ? 0.55 : 0.7 });
    res[name] = { size: [cv.width / 2, cv.height / 2], shade: [q(dark), q(light)], data: await new Promise((r) => { const f = new FileReader(); f.onload = () => r(f.result.split(',')[1]); f.readAsDataURL(bl); }) };
  }
  return res;
});
for (const [name, { data, size, shade }] of Object.entries(out)) {
  const bytes = Buffer.from(data, 'base64');
  writeFileSync(`${here}../../crates/lens/src/sweater/${name}.webp`, bytes);
  console.log(name, bytes.length, 'bytes', size.join('x'), 'px; darkens', shade[0], 'lightens', shade[1]);
}
await b.close();
