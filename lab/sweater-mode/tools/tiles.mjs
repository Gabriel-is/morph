// Saves the tiles as WebP: node lab/sweater-mode/tools/tiles.mjs
import { createRequire } from 'node:module';
import { writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
const here = fileURLToPath(new URL('.', import.meta.url));
const { chromium } = createRequire(here + '../../../tests/')('playwright-core');
const b = await chromium.launch({ channel: 'chrome', headless: true });
const p = await b.newPage();
await p.goto(`file://${here}tiles.html`);
for (const [name, url] of Object.entries(await p.evaluate(() => window.tiles()))) {
  const bytes = Buffer.from(url.split(',')[1], 'base64');
  writeFileSync(`${here}../../../crates/lens/src/sweater/${name}.webp`, bytes);
  console.log(name, bytes.length);
}
await b.close();
