// Photograph a page off screen: node shoot.mjs <file or url> <out.png> [width] [height|full]
import { createRequire } from 'node:module';
import { resolve } from 'node:path';
import { existsSync } from 'node:fs';
const require = createRequire(process.env.PW_FROM || resolve(import.meta.dirname, '../../tests/package.json'));
let pw; try { pw = require('playwright'); } catch { pw = require('playwright-core'); }
const [, , what, out, width = '1280', height = 'full'] = process.argv;
const browser = await pw.chromium.launch(process.env.CHROME ? { executablePath: process.env.CHROME } : {});
const page = await browser.newPage({ viewport: { width: +width, height: height === 'full' ? 900 : +height }, deviceScaleFactor: 2 });
page.on('pageerror', (e) => console.log('page error:', e.message));
page.on('console', (m) => console.log(m.text()));
await page.goto(existsSync(what) ? 'file://' + resolve(what) : what);
await page.waitForFunction(() => window.done, null, { timeout: 120000 }).catch(() => console.log('never finished'));
console.log(JSON.stringify(await page.evaluate(() => window.times)));
await page.screenshot({ path: out, fullPage: height === 'full' });
await browser.close();
