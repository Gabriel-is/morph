// Themes, bite T2 (docs/design/themes.md): text that could be read still can
// be, measured from pixels, and the keyboard focus always shows.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { FIXTURES, launchMorph, connectBridge } from '../lib/harness.js';
import { contrast, lost } from '../lib/contrast.js';

const trails = readFileSync(join(FIXTURES, 'theme.html'), 'utf8');
const PAGES = {
  '/light': trails,
  '/dark': trails.replace('<body class="">', '<body class="dark">'),
  // Refuses the theme's pictures, so it draws the wool with gradients.
  '/strict': trails.replace(/<!-- 43.*-->/, `<meta http-equiv="Content-Security-Policy" content="img-src 'self'">`),
  '/shop': readFileSync(join(FIXTURES, 'theme-shop.html'), 'utf8'),
};

async function open(t, pages = PAGES) {
  const server = createServer((req, res) => (pages[req.url] ? res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' }).end(pages[req.url]) : res.writeHead(404).end()));
  await new Promise((r) => server.listen(0, '127.0.0.1', r));
  t.after(() => new Promise((r) => { server.close(r); server.closeAllConnections(); }));
  const morph = await launchMorph({ loopback: true, extraArgs: ['--themes'] });
  t.after(() => morph.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  const pw = await morph.connectPlaywright();
  t.after(() => pw.close());
  const page = pw.contexts()[0].pages()[0];
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.emulateMedia({ reducedMotion: 'reduce' }); // not being made: there's a test for that
  const visit = async (path) => { await page.goto(`http://127.0.0.1:${server.address().port}${path}`); };
  // Until everything near the screen that gets drawn has been.
  const drawn = async () => {
    let last;
    await until(() => page.evaluate(() => { const n = [...document.adoptedStyleSheets].reduce((n, s) => n + (s.cssRules[0]?.cssRules?.length ?? 0), 0); return new Promise((r) => setTimeout(() => r(n), 350)); }).then((n) => { const same = n === last; last = n; return same; }), 'drawn');
  };
  const wear = async () => {
    await mcp.tool('apply_theme', { theme: 'sweater', observe: 'none' });
    await until(() => page.evaluate(() => document.querySelectorAll('[data-morph-yarn]').length > 1), 'dressed');
    await drawn();
  };
  return { mcp, page, visit, wear, drawn };
}
async function until(f, why) {
  for (let i = 0; i < 100; i++) { if (await f()) return; await new Promise((r) => setTimeout(r, 100)); }
  assert.fail(why);
}
const color = (page, sel, pseudo) => page.evaluate(([s, p]) => getComputedStyle(document.querySelector(s), p).color, [sel, pseudo]);

test('text that could be read still can be, on light, dark and strict pages and in a shop', async (t) => {
  const { mcp, page, visit, wear } = await open(t);
  for (const path of Object.keys(PAGES)) {
    await visit(path);
    const before = await contrast(page), width = await page.evaluate(() => document.documentElement.scrollWidth);
    const least = path === '/shop' ? 30 : 55;
    assert.ok(before.filter((x) => x.enough).length > least, `${path}: only ${before.length} pieces of text found`);
    const over = path === '/shop' && await color(page, '#b + .over');
    await wear();
    const after = await contrast(page);
    assert.ok(after.length >= before.length, `${path}: some text went missing`);
    assert.deepEqual(lost(before, after), [], path);
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth) <= width, `${path}: no sideways scrolling`);
    if (path === '/strict') assert.match(await page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue('--mk')), /gradient/, 'without pictures');
    if (path === '/shop') assert.equal(await color(page, '#b + .over'), over, "words on a photo keep the site's colour");
    await mcp.tool('remove_lens', { observe: 'none' });
  }
});

test('the keyboard focus shows on everything that can have it', async (t) => {
  const { page, visit, wear } = await open(t);
  const cdp = await page.context().newCDPSession(page);
  const shoot = async ([x, y, width, height]) => (await cdp.send('Page.captureScreenshot', { format: 'png', clip: { x: Math.max(0, x - 8), y: Math.max(0, y - 8), width: width + 16, height: height + 16, scale: 1 } })).data;
  const drawn = () => page.evaluate(() => new Promise((r) => { requestAnimationFrame(() => requestAnimationFrame(r)); setTimeout(r, 200); }));
  for (const path of ['/light', '/dark']) {
    await visit(path);
    await wear();
    const seen = [];
    for (let i = 0; i < 60; i++) {
      await page.keyboard.press('Tab');
      const at = await page.evaluate(() => { const e = document.activeElement; if (!e || e === document.body) return null; const r = e.getBoundingClientRect(); return { name: e.id || e.textContent.trim() || e.placeholder, box: [r.x, r.y, r.width, r.height] }; });
      if (at && at.name === seen.at(-1)) continue; // the parts of a date
      if (!at || seen.includes(at.name)) break;
      seen.push(at.name);
      await drawn();
      const on = await shoot(at.box);
      await page.evaluate(() => { window.last = document.activeElement; last.blur(); });
      await drawn();
      const off = await shoot(at.box);
      await page.evaluate(() => last.focus());
      // Pixels around it that differ by a contrast of 3 or more.
      const changed = await page.evaluate(async (shots) => {
        const lin = (v) => { v /= 255; return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }, lum = (d, i) => 0.2126 * lin(d[i]) + 0.7152 * lin(d[i + 1]) + 0.0722 * lin(d[i + 2]);
        const [a, b] = await Promise.all(shots.map(async (s) => {
          const img = await createImageBitmap(new Blob([Uint8Array.from(atob(s), (c) => c.charCodeAt(0))])), c = new OffscreenCanvas(img.width, img.height).getContext('2d');
          c.drawImage(img, 0, 0);
          return c.getImageData(0, 0, img.width, img.height).data;
        }));
        let n = 0;
        for (let i = 0; i < a.length; i += 4) { const [p, q] = [lum(a, i), lum(b, i)]; if ((Math.max(p, q) + 0.05) / (Math.min(p, q) + 0.05) >= 3) n++; }
        return n;
      }, [on, off]);
      assert.ok(changed > at.box[2] + at.box[3], `${path}: the focus on "${at.name}" can't be seen (${changed} pixels)`);
    }
    for (const name of ['Walks', 'Search', 'mail', 'pass', 'hut', 'wish', 'free', 'far', 'meal', 'book', 'ask', 'What to bring', 'custom']) assert.ok(seen.includes(name), `${path}: never got to ${name}: ${seen}`);
  }
});

test('words that come later are dyed too, but not in what is being edited', async (t) => {
  const { page, visit, wear } = await open(t, { '/': `<!doctype html><title>Page</title><style>body { background: rgb(17, 17, 17); color: rgb(238, 238, 238) } p { color: rgb(119, 119, 119) }</style>
    <h1>Title</h1><p id="was">Words</p><p id="added"></p><p id="filled"></p><my-row id="row"></my-row><div contenteditable><p id="edited"></p></div>
    <script>document.getElementById('filled').append(''); customElements.define('my-row', class extends HTMLElement { constructor() { super(); this.style.color = 'rgb(119, 119, 119)'; this.attachShadow({ mode: 'open' }); } })</script>` });
  await visit('/');
  const plain = await color(page, '#was');
  await wear();
  const dyed = await color(page, '#was');
  assert.notEqual(dyed, plain);
  await page.evaluate(() => {
    document.getElementById('added').textContent = 'Words';
    document.getElementById('filled').firstChild.data = 'Words';
    document.getElementById('row').shadowRoot.append('Words');
    document.getElementById('edited').textContent = 'Words';
  });
  for (const id of ['added', 'filled', 'row']) await until(async () => await color(page, `#${id}`) === dyed, `#${id} is dyed`);
  await new Promise((r) => setTimeout(r, 300));
  assert.equal(await page.evaluate(() => document.getElementById('edited').hasAttribute('data-morph-yarn')), false);
});

test('fields, faded text and words made of a gradient', async (t) => {
  const { page, visit, wear } = await open(t, { '/': `<!doctype html><title>Page</title><style>
      body { background: rgb(22, 24, 29); color: rgb(216, 219, 224) } #faded { opacity: .45 } #hint::placeholder { color: rgb(117, 117, 117) }
      #fancy { background: linear-gradient(90deg, rgb(255, 200, 0), rgb(120, 200, 255)); -webkit-background-clip: text; background-clip: text; color: transparent }
      #ghost { background: linear-gradient(rgb(22, 24, 29), rgba(0, 0, 0, 0)); -webkit-background-clip: text; background-clip: text; color: transparent }
      #hero { background: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg'/%3E") center / cover; height: 60px } #hero b { background: linear-gradient(90deg, rgb(255, 255, 0), rgb(0, 255, 255)); -webkit-background-clip: text; background-clip: text; -webkit-text-fill-color: transparent }
      #tint { background: rgba(255, 255, 255, .05); color: rgb(34, 36, 41) }
      #hidden::placeholder { color: rgb(255, 255, 255) } input { background: rgb(255, 255, 255) }
    </style><p id="faded">Faded words</p><h1 id="fancy">Fancy words</h1><p id="ghost">Planted words</p><div id="hero"><b>Over a photo</b></div><div id="tint">Planted <b>too</b></div><input id="hint" placeholder="A hint"><input id="hidden" placeholder="planted">
    <input id="pw" type="password" placeholder="Password">` });
  await visit('/');
  const [fade, private_] = [await page.evaluate(() => getComputedStyle(document.getElementById('fancy')).backgroundImage), await color(page, '#pw', '::placeholder')];
  const image = (sel) => page.evaluate((s) => { const c = getComputedStyle(document.querySelector(s)); return [c.backgroundImage, c.webkitTextFillColor].join(); }, sel), hero = await image('#hero b');
  await wear();
  const now = await contrast(page), piece = (text) => now.find((x) => x.text === text);
  assert.ok(piece('Faded words').enough, JSON.stringify(piece('Faded words')));
  assert.ok(piece('A hint').enough, JSON.stringify(piece('A hint')));
  assert.ok(piece('planted').typical < 1.3, "a hint in the field's colour isn't brought out");
  assert.equal(await color(page, '#pw', '::placeholder'), private_);
  const made = await page.evaluate(() => getComputedStyle(document.getElementById('fancy')).backgroundImage);
  assert.match(made, /^linear-gradient\(90deg, rgb/);
  assert.notEqual(made, fade);
  const rgb = (c) => [...c.matchAll(/rgb\((\d+), (\d+), (\d+)\)/g)].map((m) => m.slice(1).map(Number));
  const lum = (c) => c.map((v) => v / 255).map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)).reduce((n, v, i) => n + v * [0.2126, 0.7152, 0.0722][i], 0);
  const ratio = (a, b) => (Math.max(lum(a), lum(b)) + 0.05) / (Math.min(lum(a), lum(b)) + 0.05);
  const [wool] = rgb(await page.evaluate(() => getComputedStyle(document.body).backgroundColor));
  assert.equal(rgb(made).length, 2);
  for (const c of rgb(made)) assert.ok(ratio(c, wool) >= 4.5, `${c} on ${wool}`);
  const ghost = rgb((await image('#ghost')).split(',rgb')[0]);
  assert.equal(ghost.length, 2);
  for (const c of ghost) assert.ok(ratio(c, wool) < 1.15, `planted words in a gradient stay hidden: ${c} on ${wool}`);
  assert.equal(await image('#hero b'), hero, 'over a photo it is left as it is');
  assert.equal(await page.evaluate(() => getComputedStyle(document.getElementById('faded')).opacity), '1', 'the fade went into the colour');
  // Read on its own, a part of hidden words must stay hidden too.
  const planted = await color(page, '#tint');
  await page.evaluate(() => { document.querySelector('#tint b').className = 'again'; });
  await new Promise((r) => setTimeout(r, 500));
  assert.equal(await color(page, '#tint b'), planted);
});

test('words over a box that comes later in the page', async (t) => {
  const { page, visit, wear } = await open(t, { '/': `<!doctype html><title>Page</title><style>body { background: rgb(255, 255, 255) } div { position: relative; width: 300px; height: 80px } span { position: absolute; z-index: 2; left: 10px; top: 10px; color: rgb(255, 255, 255) } i { position: absolute; inset: 0; background: rgb(20, 40, 90) }</style>
    <h1>Title</h1><div><span>Caption</span><i></i></div>` });
  await visit('/');
  const before = await contrast(page);
  assert.ok(before.find((x) => x.text === 'Caption').enough);
  await wear();
  assert.deepEqual(lost(before, await contrast(page)), []);
});

test('words over a photo that loads late get their own colour back', async (t) => {
  const { page, visit, wear } = await open(t, { '/': `<!doctype html><title>Page</title><style>body { background: rgb(255, 255, 255) } div { position: relative; width: 300px } img { display: block; width: 100% } span { position: absolute; left: 10px; top: 10px; color: rgb(120, 200, 160) }</style>
    <h1>Title</h1><div><img id="photo" alt=""><span id="over">Caption</span></div>` });
  await visit('/');
  const own = await color(page, '#over');
  await wear();
  assert.notEqual(await color(page, '#over'), own, 'dyed for the wool so far');
  await page.evaluate(() => { const c = document.createElement('canvas'); c.width = 300; c.height = 200; c.getContext('2d').fillRect(0, 0, 300, 200); document.getElementById('photo').src = c.toDataURL(); });
  await until(async () => await color(page, '#over') === own, "the site's own colour");
});

test('a page with more colours than the theme holds keeps the look it has', async (t) => {
  const boxes = Array.from({ length: 1500 }, (_, i) => `<p style="background: rgb(${40 + (i % 17) * 10}, ${40 + (Math.floor(i / 17) % 17) * 10}, ${40 + Math.floor(i / 289) * 10}); color: rgb(${i % 90}, ${i % 70}, 0)">x</p>`).join('');
  const { page, visit, wear, drawn } = await open(t, { '/': `<!doctype html><title>Page</title><h1 id="top">Title</h1><p id="card" style="background: rgb(240, 240, 255)">Card</p>${boxes}<h2 style="color: rgb(118, 0, 119)">Last words</h2>` });
  await visit('/');
  await wear();
  const marks = (sel) => page.evaluate((s) => document.querySelector(s).getAttribute('data-morph-yarn'), sel);
  await until(() => page.evaluate(() => { const last = window.count; window.count = document.querySelectorAll('[data-morph-yarn]').length; return last === window.count; }), 'settled');
  assert.equal(await marks('p:last-of-type'), null, 'it did run out, or this tests nothing');
  const before = await marks('#card');
  assert.ok(before);
  await page.evaluate(() => scrollTo(0, document.documentElement.scrollHeight));
  await drawn();
  const last = (await contrast(page)).find((x) => x.text === 'Last words');
  assert.ok(last.enough, `text there's no room for can be read: ${JSON.stringify(last)}`);
  await page.evaluate(() => { document.getElementById('card').className = 'again'; document.getElementById('top').className = 'again'; });
  await new Promise((r) => setTimeout(r, 800));
  assert.equal(await marks('#card'), before, 'read again, dressed the same');
  assert.ok(await marks('#top'));
});

const ARTICLE = `<!doctype html><title>Page</title><style>body { margin: 0; background: rgb(255, 255, 255); font: 16px sans-serif } header { height: 60px; padding: 10px 40px } main { display: grid; grid-template-columns: 220px 1fr; gap: 50px; padding: 40px } p { margin: 0 0 12px } a { color: rgb(0, 80, 200) } img { width: 300px; height: 180px; display: block }</style>
  <header><a href="#">Home</a></header><main><nav>${'<p><a href="#">A link</a></p>'.repeat(8)}</nav><article><h1>A walk in the hills</h1><p id="lead">${'Words to read here. '.repeat(30)}</p><h2>What to <a href="#x">bring</a></h2><h2 id="planted">Say <span style="color: rgb(255, 255, 255)">nothing</span></h2><p>${'More to read. '.repeat(30)}</p><img id="photo" src="/photo.jpg" alt=""></article></main>`;

test('pieces are sewn on, headings are drawn over their own words, and nothing moves', async (t) => {
  const { mcp, page, visit, wear } = await open(t, { '/': ARTICLE });
  await visit('/');
  const boxes = () => page.evaluate(() => [...document.querySelectorAll('body *')].map((e) => { const b = e.getBoundingClientRect(); return [b.x, b.y, b.width, b.height].map(Math.round).join(); }).join(' '));
  const before = await contrast(page), at = await boxes(), html = await page.evaluate(() => document.documentElement.outerHTML);
  await wear();
  const css = (sel, k) => page.evaluate(([q, k_]) => getComputedStyle(document.querySelector(q))[k_], [sel, k]);
  assert.equal(await boxes(), at);
  assert.match(await css('html', 'backgroundImage'), /url/, 'a knitted ground');
  assert.equal(await css('body', 'backgroundImage'), 'none');
  for (const sel of ['article', 'nav']) assert.match(await css(sel, 'borderImageSource'), /url/, `${sel} is sewn on`);
  for (const sel of ['h1', 'h2']) {
    assert.match(await css(sel, 'borderImageSource'), /url/, `${sel} is drawn`);
    assert.equal(await css(sel, 'webkitTextFillColor'), 'rgba(0, 0, 0, 0)');
  }
  assert.equal(await css('h2 a', 'webkitTextFillColor'), 'rgba(0, 0, 0, 0)', 'a link in it too');
  assert.notEqual(await css('#planted', 'webkitTextFillColor'), 'rgba(0, 0, 0, 0)', "a heading with hidden words isn't drawn: that would show them");
  assert.equal(await page.evaluate(() => { getSelection().selectAllChildren(document.querySelector('h1')); const words = String(getSelection()); getSelection().removeAllRanges(); return words; }), 'A walk in the hills', 'its words can still be copied');
  const after = await contrast(page);
  assert.deepEqual(lost(before, after), []);
  assert.equal(after.find((x) => x.text === 'A walk in the hills').color, 'drawn');
  // Other words at the same place are drawn again; until then they're plain.
  for (const [sel, change] of [['h1', () => { document.querySelector('h1').firstChild.data = 'Another walk'; }], ['h1', () => { document.querySelector('h1').textContent = 'A third walk'; }], ['h2', () => { document.querySelector('h2 a').firstChild.data = 'leave'; }]]) {
    const was = await css(sel, 'borderImageSource');
    await page.evaluate(change);
    assert.notEqual(await css(sel, 'webkitTextFillColor'), 'rgba(0, 0, 0, 0)', 'the new words show at once');
    assert.notEqual(await css(sel, 'borderImageSource'), was, 'and the old drawing is gone');
    await until(async () => /url/.test(await css(sel, 'borderImageSource')), 'drawn again');
    assert.notEqual(await css(sel, 'borderImageSource'), was);
  }
  // A part that gets hidden mustn't stay in the drawing.
  await page.evaluate(() => { document.querySelector('h2 a').setAttribute('style', 'visibility: hidden'); });
  await until(async () => (await css('h2', 'webkitTextFillColor')) !== 'rgba(0, 0, 0, 0)', 'no drawing with hidden words in it');
  await page.evaluate(() => { document.querySelector('h1').textContent = 'A walk in the hills'; const a = document.querySelector('h2 a'); a.removeAttribute('style'); a.firstChild.data = 'bring'; });
  await mcp.tool('remove_lens', { observe: 'none' });
  assert.equal(await page.evaluate(() => document.documentElement.outerHTML), html);
});

test('it is knitted in front of whoever is watching, and a key finishes it', async (t) => {
  const { mcp, page, visit } = await open(t, { '/': ARTICLE });
  const film = () => page.evaluate(() => document.getAnimations().filter((a) => a.effect.pseudoElement === '::view-transition-old(root)').map((a) => a.animationName).join());
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await visit('/');
  if (await page.evaluate(() => document.visibilityState) !== 'visible') return t.skip('nobody can see this window');
  await mcp.tool('apply_theme', { theme: 'sweater', observe: 'none' });
  await until(async () => await film() === 'morph-rows', 'being knitted');
  await page.keyboard.press('Shift');
  await until(async () => await film() === '', 'finished at once');
  assert.ok(await page.evaluate(() => document.querySelectorAll('[data-morph-yarn]').length) > 10, 'and it is on');
  await mcp.tool('remove_lens', { observe: 'none' });
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await mcp.tool('apply_theme', { theme: 'sweater', observe: 'none' });
  await until(() => page.evaluate(() => document.querySelectorAll('[data-morph-yarn]').length > 10), 'on');
  assert.equal(await film(), '', 'no film for people who ask for less motion');
});

test('it stays cut and sewn when the window or the styles change', async (t) => {
  const { page, visit, wear } = await open(t, { '/': ARTICLE });
  const sewn = () => page.evaluate(() => { const image = (q, k) => /url/.test(getComputedStyle(document.querySelector(q))[k]); return image('html', 'backgroundImage') && !image('body', 'backgroundImage') && ['article', 'nav'].every((q) => image(q, 'borderImageSource')); });
  const ground = () => page.evaluate(() => getComputedStyle(document.documentElement).backgroundColor);
  await visit('/');
  await wear();
  assert.ok(await sewn());
  const was = await ground();
  const changes = {
    'a smaller window': () => page.setViewportSize({ width: 1100, height: 700 }),
    'a style sheet that comes late': () => page.evaluate(() => { const s = document.createElement('style'); s.id = 'late'; s.textContent = 'p { margin-bottom: 14px }'; document.head.append(s); }),
    'one that goes': () => page.evaluate(() => document.getElementById('late').remove()),
  };
  for (const [what, change] of Object.entries(changes)) {
    await change();
    await new Promise((r) => setTimeout(r, 900)); // read again by now
    assert.ok(await sewn(), what);
    assert.equal(await ground(), was, `${what}: the same wool, not dyed twice`);
  }
});

test('a heading is only drawn if all of it can be, and as it reads', async (t) => {
  const page_ = (h) => ARTICLE.replace('<h1>', `<style>
    #before::before { content: '1. ' } #after span::after { content: '\\2192' } #logo { text-indent: -9999px; background: url(/logo.png) no-repeat } #pushed { text-indent: -9999px }
    #none span { font-size: 0 } #clip span { clip-path: inset(50%) } #cut span { display: inline-block; width: 0; height: 1em; overflow: hidden } #blur span { filter: blur(9px) } #empty::before { content: '' } #link span::after { content: '#' }
    </style>${h}<h1>`);
  const not = ['before', 'after', 'logo', 'pushed', 'none', 'clip', 'cut', 'blur'];
  const pairs = [['Git<b>Hub</b> now', 'GitHub now'], ['<a>Bring</a>? Yes', 'Bring? Yes'], ['<span style="text-transform: capitalize">what to bring</span>', 'What To Bring'], ['<span style="text-transform: lowercase">QUIET</span>', 'quiet']];
  const two = (i) => pairs.map((p, n) => `<h2 id="p${n}">${p[i]}</h2>`).join('').replaceAll('<b>', '<b style="color: inherit">');
  const { page, visit, wear } = await open(t, { '/not': page_([...not, 'empty', 'link'].map((id) => `<h2 id="${id}">Some <span>words</span></h2>`).join('')), '/a': page_(two(0)), '/b': page_(two(1)) });
  const image = (id) => page.evaluate((i) => getComputedStyle(document.getElementById(i)).borderImageSource, id);
  await visit('/not');
  await wear();
  await until(async () => /url/.test(await image('empty')), 'one with nothing in the way is drawn');
  await until(async () => /url/.test(await image('link')), 'one with a link mark is too');
  assert.notEqual(await page.evaluate(() => getComputedStyle(document.querySelector('#link span'), '::after').webkitTextFillColor), 'rgba(0, 0, 0, 0)', 'which still shows');
  for (const id of not) {
    assert.ok(await image(id) === 'none', `#${id} is left as it was`);
    assert.notEqual(await page.evaluate((i) => getComputedStyle(document.getElementById(i)).webkitTextFillColor, id), 'rgba(0, 0, 0, 0)', id);
  }
  const drawings = [];
  for (const path of ['/a', '/b']) {
    await visit(path);
    await wear();
    for (const n of pairs.keys()) await until(async () => /url/.test(await image(`p${n}`)), `${path} ${n} is drawn`);
    drawings.push(await Promise.all(pairs.map((_, n) => image(`p${n}`))));
  }
  for (const [n, p] of pairs.entries()) assert.ok(drawings[0][n] === drawings[1][n], `${p[0]} is drawn as "${p[1]}"`);
});
