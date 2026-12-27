// Dress a real page and photograph it: node sites.mjs <site> <out.png> [width] [height] [scroll]
// FILM=<folder> also saves the making of it, frame by frame.
// Or watch it happen in a window: node sites.mjs <site> live
// Pictures of other people's sites stay on this machine (lab/sweater-mode/local).
import { createRequire } from 'node:module';
import { resolve } from 'node:path';
const require = createRequire(resolve(import.meta.dirname, '../../tests/package.json'));
let pw; try { pw = require('playwright'); } catch { pw = require('playwright-core'); }
export const SITES = {
  wiki: {
    url: 'https://en.wikipedia.org/wiki/Knitting',
    header: '.vector-header-container', clear: '.vector-header, .vector-pinned-container, .mw-page-container, .mw-page-container-inner, .vector-sticky-pinned-container, .mw-content-container, .vector-page-toolbar, .vector-page-toolbar-container, .vector-pinnable-element, .vector-toc, .mw-footer-container, .vector-column-end',
    panels: 'main#content', sides: '.vector-toc, #vector-appearance', field: '.cdx-text-input__input',
    title: '#firstHeading', titleScale: 1.35, fat: 2, yarn: 2.6, radio: '.cdx-radio__icon', bandTop: 66, labels: '.mw-logo, nav.vector-user-links, .vector-main-menu-landmark', stitch: 'main .hatnote, .ambox td, main figcaption, .vector-toc-list-item > a, .vector-menu-content-list > li:not(#ca-watchstar):not(#ca-watch) > a, #siteSub, #vector-appearance .cdx-label', cords: 'main .mw-heading2 h2', headings: 'main .mw-heading3 h3', buttons: '.cdx-search-input__end-button, .cdx-button--action-progressive',
    pictures: 'main figure img, main .thumb img, main figure video, main .infobox img', lead: 'main .mw-parser-output p',
    css: '#siteNotice,#centralNotice{display:none!important} html,body{background:none!important} #ca-watchstar,#ca-watch,#vector-page-titlebar-toc,.mw-indicators,.vector-page-tools-landmark,.magnify{display:none!important} .mw-page-container{margin-top:142px!important;padding-top:0!important} #firstHeading{font-size:76px!important;line-height:1.25!important} .vector-toc,#vector-appearance,.vector-sticky-pinned-container{overflow:visible!important;max-height:none!important;mask:none!important} .vector-sticky-pinned-container::after{display:none!important} main#content{padding:14px 26px!important} #firstHeading{padding:18px 0 20px!important;border:0!important;overflow:visible!important} .mw-body-header{border:0!important;box-shadow:none!important;overflow:visible!important} main h2{border:0!important;padding-top:12px!important;overflow:visible!important} .vector-toc,#vector-appearance{padding:14px!important} .vector-sticky-pinned-container{clip-path:none!important;contain:none!important;padding-top:18px!important} .mw-heading2 h2{font-size:38px!important} .mw-heading3 h3{font-size:22px!important} .tmulti *{background:none!important;border-color:transparent!important} .infobox{background:#c9d3cf88!important;border:2px dashed #c79a3a!important;border-radius:10px;padding:10px!important} .infobox *{background:none!important} .ambox{background:#e9c46a55!important;border:2px dashed #b23a35!important;border-radius:10px} figure,figure *{background:none!important;border-color:transparent!important} #firstHeading{letter-spacing:2px}',
  },
  news: {
    url: 'https://news.ycombinator.com/', clear: '#hnmain, #hnmain table, #hnmain td, #hnmain tr', cuff: '#hnmain > tbody > tr:first-child > td', labels: '.pagetop', panels: '#hnmain > tbody > tr:nth-child(3) > td',
    title: '.hnname', titleScale: 1, yarn: 1.7, stitch: '.titleline > a, .rank', z: 3, bandTop: 0,
    colors: { ground: '#d9692c', pile2: '#d9692c', ink: '#3a2a20', link: '#7a3417', pop: '#24506b', panel: '#f1e6cf' },
    css: 'body{margin:0!important} #hnmain{width:min(1100px,86%)!important} .titleline a{font-size:17px!important} .hnname,.hnname a{font-size:46px!important;font-weight:400} .hnname{display:inline-block;padding:4px 34px 8px 10px} .pagetop{display:inline-block;background:none} .hnname a{line-height:1.2} #hnmain>tbody>tr:first-child>td{padding:10px!important} .pagetop{font-size:16px!important} .rank{font-size:16px!important} .subtext{font-size:12px!important;padding-bottom:9px!important} #hnmain>tbody>tr:nth-child(3)>td{padding:22px 26px!important} #hnmain>tbody>tr:nth-child(2){height:44px!important} .votearrow{filter:sepia(1) saturate(4)}',
  },
};
SITES.dog = { ...SITES.wiki, url: 'https://en.wikipedia.org/wiki/Golden_Retriever', knitted: 'figure', seed: 9, colors: { ground: '#7d2430', pop: '#2f6146', trim: '#e0b14e', link: '#2b4f7c', side: '#e3d2b4', band: '#234a3a' } };
if (process.argv[2]) {
  const live = process.argv[3] === 'live', [, , name, out, width = '1360', height = '850', scroll = '0'] = process.argv, site = SITES[name];
  if (!site) { console.log('Pick one of: ' + Object.keys(SITES).join(', ')); process.exit(1); }
  const browser = await pw.chromium.launch({ ...(process.env.CHROME ? { executablePath: process.env.CHROME } : { channel: 'chrome' }), headless: !live || !!process.env.HIDDEN });
  const page = await browser.newPage({ viewport: { width: +width, height: +height }, deviceScaleFactor: 2, bypassCSP: true });
  page.on('pageerror', (e) => console.log('page error:', e.message));
  page.on('console', (m) => m.text().startsWith('picture') && console.log(m.text()));
  await page.goto(site.url, { waitUntil: 'networkidle' });
  await page.addStyleTag({ content: '#siteNotice,#centralNotice{display:none!important}' });
  if (process.env.BEFORE) await page.screenshot({ path: process.env.BEFORE });
  if (live || process.env.FILM) { site.animate = true; site.old = 'data:image/jpeg;base64,' + (await page.screenshot({ type: 'jpeg', quality: 88 })).toString('base64'); }
  await page.addStyleTag({ content: site.css || '' });
  for (const f of ['yarn.js', 'film.js', 'wear.js']) await page.addScriptTag({ path: resolve(import.meta.dirname, f) });
  await page.evaluate((y) => scrollTo(0, y), +scroll);
  console.log(JSON.stringify(await page.evaluate((s) => wear(s), site)));
  if (live) { const t = Date.now(); await page.evaluate(() => film.play()); console.log(`made in ${((Date.now() - t) / 1000).toFixed(1)} s; close the window when you're done`); if (!process.env.HIDDEN) await page.waitForEvent('close', { timeout: 0 }).catch(() => {}); await browser.close(); process.exit(0); }
  if (process.env.FILM) {
    const n = await page.evaluate(() => film.frames);
    for (let i = 0; i <= n; i++) { await page.evaluate((k) => film.frame(k), i); await page.screenshot({ path: `${process.env.FILM}/${String(i).padStart(4, '0')}.jpg`, type: 'jpeg', quality: 90 }); }
    console.log(n + ' frames');
  }
  await page.waitForTimeout(400);
  await page.screenshot({ path: out });
  await browser.close();
}
