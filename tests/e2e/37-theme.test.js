// Themes, bite T1 (docs/design/themes.md): an agent or a kept file can only
// name one, it comes off without a trace, private fields and planted text stay
// as they were, and without --themes there's no way to one.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { mkdtempSync, mkdirSync, writeFileSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { FIXTURES, launchMorph, serveFixtures, connectBridge } from '../lib/harness.js';

// Without ad lists, whose hiding rules are a style list of Morph's too.
const NO_LISTS = `--adblock-lists=${FIXTURES}/filters-none`;

const YARN = '[data-morph-yarn]';
const RED = 'h1 { letter-spacing: 7px !important }'; // an ordinary remix, easy to tell apart
const newProfile = (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'morph-test-'));
  t.after(() => rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }));
  return dir;
};
const file = (profile, site) => join(profile, 'lenses', `${site.replace(/[:[\]]/g, '+')}.json`);
function write(profile, site, calls) {
  mkdirSync(join(profile, 'lenses'), { recursive: true });
  writeFileSync(file(profile, site), JSON.stringify({ version: 1, site, calls }));
  return readFileSync(file(profile, site), 'utf8');
}
async function open(t, opts) {
  const morph = await launchMorph({ loopback: true, ...opts });
  t.after(() => morph.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  const pw = await morph.connectPlaywright();
  t.after(() => pw.close());
  const page = pw.contexts()[0].pages()[0];
  await page.waitForLoadState('load');
  await page.emulateMedia({ reducedMotion: 'reduce' }); // put on at once, not knitted
  return { morph, mcp, pw, page };
}
async function serve(t, pages) {
  const server = createServer(async (req, res) => {
    if (!pages[req.url]) return res.writeHead(404).end();
    const late = req.url.match(/late(\d+)/);
    if (late) await new Promise((r) => setTimeout(r, +late[1]));
    res.writeHead(200, { 'content-type': req.url.endsWith('.css') ? 'text/css' : 'text/html; charset=utf-8' }).end(pages[req.url]);
  });
  await new Promise((r) => server.listen(0, '127.0.0.1', r));
  t.after(() => new Promise((r) => { server.close(r); server.closeAllConnections(); }));
  return { site: `127.0.0.1:${server.address().port}`, url: (p) => `http://127.0.0.1:${server.address().port}${p}` };
}
async function until(f, why) {
  for (let i = 0; i < 100; i++) { if (await f()) return; await new Promise((r) => setTimeout(r, 100)); }
  assert.fail(why);
}
const dressed = (page) => page.evaluate((y) => document.querySelectorAll(y).length, YARN);
const html = (page) => page.evaluate(() => document.documentElement.outerHTML);
const spacing = (page) => page.evaluate(() => getComputedStyle(document.querySelector('h1')).letterSpacing);
/** Everything about an element's look, but for the page's scrollbar colour and variables. */
const looks = (page, sel) => page.evaluate((s) => { const c = getComputedStyle(document.querySelector(s)); return Object.fromEntries([...c].filter((k) => k !== 'scrollbar-color' && !k.startsWith('--')).map((k) => [k, c.getPropertyValue(k)])); }, sel);
/** A frame's element also takes on the text colour around it, which its page never sees. */
const frameLooks = async (page) => Object.fromEntries(Object.entries(await looks(page, 'iframe')).filter(([k]) => !/color$/.test(k) || k === 'background-color'));

test('put on by name, taken off without a trace, kept, and undone with "Show original"', async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const profileDir = newProfile(t);
  const { mcp, pw, page } = await open(t, { url: site.url('lens.html'), profileDir, extraArgs: ['--themes', '--test-only-keep-answer=keep', NO_LISTS] });
  const cdp = await pw.newBrowserCDPSession();
  const mark = async () => (await cdp.send('Morph.listLenses')).open[0];
  assert.deepEqual((await mcp.client.listTools()).tools.find((x) => x.name === 'apply_theme').inputSchema.properties.theme.enum, ['sweater']);

  const original = await html(page), password = await looks(page, 'input[name=pw]'), frame = await frameLooks(page);
  for (const theme of ['constructor', '__proto__', 'Sweater', 'sweater"); alert(1)', '']) await assert.rejects(mcp.tool('apply_theme', { theme }), /no theme called/, theme);
  assert.equal(await html(page), original, 'a refused name changes nothing');

  assert.match((await mcp.tool('apply_theme', { theme: 'sweater' })).digest, /now wears the sweater theme/);
  await until(async () => await dressed(page) > 10, 'dressed');
  assert.match((await mcp.tool('apply_theme', { theme: 'sweater' })).digest, /already wears/);
  assert.match(await page.evaluate(() => [document.documentElement, document.body].map((e) => getComputedStyle(e).backgroundImage).join()), /url|gradient/, 'wool');
  assert.deepEqual(await looks(page, 'input[name=pw]'), password, 'the password field is untouched');
  assert.deepEqual(await frameLooks(page), frame, 'so is the frame');
  await page.focus('input[name=pw]');
  assert.notEqual((await looks(page, 'input[name=pw]'))['outline-color'], 'rgb(29, 95, 196)', 'focused too');
  await page.evaluate(() => document.activeElement.blur());

  const snap = await mcp.tool('snapshot');
  assert.equal(snap.remixed, true);
  assert.match(snap.snapshot, /First story/);
  assert.doesNotMatch(snap.snapshot, /Planted/, 'hidden text is still hidden from agents');

  assert.match((await mcp.tool('apply_lens', { css: RED })).digest, /wears a theme/);
  await mcp.tool('remove_lens');
  assert.equal(await html(page), original, 'taken off exactly');
  assert.equal(await page.evaluate(() => document.adoptedStyleSheets.length), 0);

  await mcp.tool('apply_theme', { theme: 'sweater' });
  const kept = await mcp.tool('keep_lens');
  assert.equal(kept.kept, true);
  assert.deepEqual(JSON.parse(readFileSync(file(profileDir, kept.site), 'utf8')).calls, [{ theme: 'sweater' }], 'the file only names it');

  await page.reload();
  await until(async () => await dressed(page) > 10, 'dressed on the next visit');
  await until(async () => (await mark())?.says === 'Remixed', 'the mark says so');
  await cdp.send('Morph.testPressMark', { id: (await mark()).id });
  await until(async () => (await mark()).says === 'Original', 'show original');
  assert.equal(await dressed(page), 0);
  await cdp.send('Morph.testPressMark', { id: (await mark()).id });
  await until(async () => await dressed(page) > 10, 'show remix');
  await page.goto(site.other('lens.html'));
  assert.equal(await dressed(page), 0, 'another site is left alone');
});

test('switched off: no tool, no keeping, and a kept theme waits in its file', async (t) => {
  const s = await serve(t, { '/': '<!doctype html><title>Page</title><h1>Title</h1><p>Text</p>' });
  const profileDir = newProfile(t);
  const before = write(profileDir, s.site, [{ theme: 'sweater' }, { css: RED, changes: [] }]);
  const { morph, mcp, pw, page } = await open(t, { url: s.url('/'), profileDir, extraArgs: ['--test-only-keep-answer=keep'] });
  assert.ok(!(await mcp.client.listTools()).tools.some((x) => x.name === 'apply_theme'));
  await assert.rejects(mcp.tool('apply_theme', { theme: 'sweater' }), /themes switched off/);
  const cdp = await pw.newBrowserCDPSession();
  await assert.rejects(cdp.send('Morph.keepLens', { site: s.site, calls: [{ theme: 'sweater' }] }), /themes switched off/);
  assert.equal(await spacing(page), '7px', 'the rest of the remix is on');
  assert.equal(await dressed(page), 0);
  const list = await mcp.client.callTool({ name: 'list_lenses', arguments: {} });
  assert.match(list.content[0].text, /the sweater theme, new styling.*without --themes/);
  assert.equal(readFileSync(file(profileDir, s.site), 'utf8'), before, "the file isn't touched");

  // Keeping something else there mustn't lose the theme they can't see.
  await mcp.tool('remove_lens');
  await mcp.tool('apply_lens', { css: 'h1 { letter-spacing: 3px !important }' });
  await mcp.tool('keep_lens');
  const { calls } = JSON.parse(readFileSync(file(profileDir, s.site), 'utf8'));
  assert.deepEqual(calls.map((c) => c.theme ?? c.css), ['sweater', 'h1 { letter-spacing: 3px !important }']);
  await morph.close();

  const alone = newProfile(t);
  write(alone, s.site, [{ theme: 'sweater' }]);
  const only = await open(t, { url: s.url('/'), profileDir: alone });
  assert.equal(await dressed(only.page), 0);
  assert.equal((await only.mcp.tool('snapshot')).remixed, false);
  assert.match(only.morph.log(), /themes are off, so not worn on/);
  assert.doesNotMatch(only.morph.log(), /kept remix refused/);
});

test('a kept file can only name a theme Morph has', async (t) => {
  const s = await serve(t, { '/': '<!doctype html><title>Page</title><h1>Title</h1>' });
  for (const [calls, on] of [
    [[{ css: RED, changes: [] }, { theme: 'tinfoil' }], false],
    [[{ theme: 'sweater', css: 'h1 { background: url(https://evil.test/) }', code: 'document.title = "ran"' }], true],
  ]) {
    const profileDir = newProfile(t);
    write(profileDir, s.site, calls);
    const { morph, page } = await open(t, { url: s.url('/'), profileDir, extraArgs: ['--themes'] });
    if (on) await until(async () => await dressed(page) > 0, 'worn');
    else assert.match(morph.log(), /kept remix refused: .*no theme called "tinfoil"/);
    assert.equal(await dressed(page) > 0, on);
    assert.equal(await spacing(page), 'normal', 'a file with a bad entry is refused whole');
    assert.equal(await page.title(), 'Page');
    assert.doesNotMatch(await page.evaluate(() => getComputedStyle(document.querySelector('h1')).backgroundImage), /evil/);
    await morph.close();
  }
});

test('a page that opens with it on is cut into pieces too', async (t) => {
  const s = await serve(t, { '/': `<!doctype html><title>Page</title><style>body { margin: 0; background: rgb(255, 255, 255) } main { display: grid; grid-template-columns: 220px 1fr; gap: 50px; padding: 40px }</style><main><nav>${'<p>A line</p>'.repeat(12)}</nav><article>${`<p>${'Words to read here. '.repeat(60)}</p>`.repeat(4)}</article></main><img src="/late1500" alt="">`, '/late1500': 'no picture' });
  const profileDir = newProfile(t);
  write(profileDir, s.site, [{ theme: 'sweater' }]);
  const { page } = await open(t, { url: s.url('/'), profileDir, extraArgs: ['--themes'] });
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.reload({ waitUntil: 'commit' });
  const sewn = () => page.evaluate(() => /url/.test(getComputedStyle(document.documentElement).backgroundImage) && ['nav', 'article'].every((q) => /url/.test(getComputedStyle(document.querySelector(q)).borderImageSource)));
  await until(sewn, 'sewn');
  assert.notEqual(await page.evaluate(() => document.readyState), 'complete', 'without waiting for the pictures');
  await page.waitForLoadState('load');
  await new Promise((r) => setTimeout(r, 700)); // read again by now
  assert.ok(await sewn(), 'and once they are in');
});

test("it follows the page, and makes a site's fades again from their colours", async (t) => {
  const s = await serve(t, { '/': `<!doctype html><title>Page</title><style>
      div { height: 40px; position: relative } div::after { content: ''; position: absolute; inset: 0; }
      #plain::after { background-image: linear-gradient(to right, rgba(255, 255, 255, 0) 10%, rgb(255, 255, 255) 90%) }
      #odd::after { background-image: conic-gradient(rgb(1, 2, 3), rgb(4, 5, 6)) }
      #two::after { background-image: linear-gradient(rgb(1, 2, 3), rgb(4, 5, 6)), linear-gradient(rgb(7, 8, 9), rgb(1, 1, 1)) }
    </style><h1>Title</h1><div id="plain">a</div><div id="odd">b</div><div id="two">c</div>
    <input id="field" value="x"><input id="userPin" value="1234"><input id="a" autocomplete="cc-number"><p id="p">Text</p>` });
  const { mcp, page } = await open(t, { url: s.url('/'), extraArgs: ['--themes'] });
  const fade = (id) => page.evaluate((i) => getComputedStyle(document.getElementById(i), '::after').backgroundImage, id);
  const yarn = (sel) => page.evaluate((q) => document.querySelector(q)?.hasAttribute('data-morph-yarn'), sel);
  const [odd, two, original] = [await fade('odd'), await fade('two'), await html(page)];
  await mcp.tool('apply_theme', { theme: 'sweater' });
  await until(() => yarn('#p'), 'dressed');
  const made = /^linear-gradient\(to right, rgba\((\d+), (\d+), (\d+), 0\) 10%, rgb\(\1, \2, \3\) 90%\)$/.exec(await fade('plain'));
  assert.ok(made && made.slice(1).join() !== '255,255,255', `the same fade in wool: ${await fade('plain')}`);
  assert.equal(await fade('odd'), odd, "one it can't take apart is left alone");
  assert.equal(await fade('two'), two);
  assert.deepEqual([await yarn('#userPin'), await yarn('#a')], [false, false], 'private by name and by autocomplete');

  assert.equal(await yarn('#field'), true);
  await page.evaluate(() => { document.getElementById('field').type = 'password'; });
  await until(async () => !(await yarn('#field')), 'a field that turns private is let go');
  await page.evaluate(() => { document.getElementById('field').type = 'text'; document.body.insertAdjacentHTML('beforeend', '<p id="late">Late</p>'); });
  await until(() => yarn('#late'), 'new content');
  // What the page takes out, or copies, is as it was too.
  await page.evaluate(() => { window.out = document.getElementById('late'); out.remove(); });
  await until(() => page.evaluate(() => !out.hasAttribute('data-morph-yarn')), 'taken out by the page');
  await page.evaluate(() => { document.adoptedStyleSheets = []; document.body.append('x'); });
  await until(() => page.evaluate(() => getComputedStyle(document.documentElement).backgroundImage !== 'none'), 'a page setting its own sheets');
  await page.evaluate(() => { const c = document.getElementById('p').cloneNode(true); document.body.append(c); c.remove(); document.body.lastChild.remove(); });
  await mcp.tool('remove_lens');
  assert.equal((await html(page)).trim(), original.replace('id="field" value="x"', 'id="field" value="x" type="text"').trim());
});

test('a style sheet that arrives late is read again', async (t) => {
  const page_ = (css) => `<!doctype html><title>Page</title><link rel="stylesheet" href="${css}"><h1>Title</h1><p>Text</p>`;
  const css = 'body { background: rgb(17, 17, 17); color: rgb(238, 238, 238) } p { background: rgb(34, 34, 34); padding: 20px }';
  const s = await serve(t, { '/': page_('/now.css'), '/slow': page_('/late1200.css'), '/now.css': css, '/late1200.css': css });
  const profileDir = newProfile(t);
  write(profileDir, s.site, [{ theme: 'sweater' }]);
  const { page } = await open(t, { url: s.url('/'), profileDir, extraArgs: ['--themes'] });
  const look = () => page.evaluate(() => ['body', 'p'].map((q) => { const c = getComputedStyle(document.querySelector(q)); return [c.color, c.backgroundColor]; }).join());
  await until(async () => await dressed(page) > 1, 'worn');
  await new Promise((r) => setTimeout(r, 500));
  const quick = await look();
  assert.notEqual(quick.split('rgb(34, 34, 34)').length, 2, 'the card is dyed');
  await page.goto(s.url('/slow'));
  await until(async () => await look() === quick, 'the same as with a quick one');
});

test('colours that fade are read as the site means them', async (t) => {
  const s = await serve(t, { '/': `<!doctype html><title>Page</title><style>
      * { transition: color .3s, background-color .3s, transform 2s linear }
      body { background: rgb(255, 255, 255) } button { background: rgb(255, 255, 255); color: rgb(0, 0, 0); width: 90px; height: 40px }
      .on { background: rgb(0, 60, 200); color: rgb(255, 255, 255) } .away { transform: translateX(200px) }
      section { background: rgb(136, 136, 136); color: rgb(136, 136, 136) }
    </style><button id="b">Tab</button><button id="same" class="on">Tab</button><section>Planted <b>words</b></section>` });
  const { mcp, page } = await open(t, { url: s.url('/'), extraArgs: ['--themes'] });
  const look = (sel) => page.evaluate((q) => { const c = getComputedStyle(document.querySelector(q)); return [c.color, c.backgroundColor].join(); }, sel);
  await mcp.tool('apply_theme', { theme: 'sweater' });
  await until(async () => await dressed(page) > 3, 'dressed');
  const plain = await look('#b');
  await page.evaluate(() => { document.getElementById('b').className = 'on away'; });
  await until(async () => await look('#b') !== plain, 'it changes with the site');
  const x = () => page.evaluate(() => new DOMMatrix(getComputedStyle(document.getElementById('b')).transform).e);
  assert.ok(await x() < 190, "the site's own movement isn't cut short");
  await new Promise((r) => setTimeout(r, 800));
  assert.equal(await look('#b'), await look('#same'), 'and ends up like any other of its kind');
  await page.evaluate(() => { document.querySelector('section').className = 'again'; });
  await new Promise((r) => setTimeout(r, 1000));
  const [text, behind] = (await look('section')).split(/,(?=rgb)/);
  assert.equal(text, behind, "text in the background's colour stays that way");
  assert.equal((await look('b')).split(/,(?=rgb)/)[0], behind, 'inside it too');
});

test('it follows the pointer, the focus and what is ticked, and lets go again', async (t) => {
  const s = await serve(t, { '/': `<!doctype html><title>Page</title><style>
      div, button, label { display: block; width: 300px; height: 40px } button { background: rgb(255, 255, 255) }
      #fades { transition: background-color .15s } #fades:hover, #plain:hover, #menu:hover { background: rgb(0, 60, 200); color: rgb(255, 255, 255) }
      #field:focus { background: rgb(255, 255, 0) } #tick:checked + label { background: rgb(0, 60, 200); color: rgb(255, 255, 255) }
    </style><div id="fades">Row <b>one</b></div><div id="plain">Row two</div><button id="menu" onclick="this.setAttribute('aria-expanded', 'true')">Menu</button>
    <input id="field"><input type="checkbox" id="tick"><label id="ticked">On</label><my-row id="row"></my-row>
    <script>customElements.define('my-row', class extends HTMLElement { constructor() { super(); this.attachShadow({ mode: 'open' }).innerHTML = '<style>p { background: rgb(255, 255, 255); margin: 0 } p:hover { background: rgb(0, 60, 200); color: rgb(255, 255, 255) }</style><p>Inside</p>'; } })</script>` });
  const { mcp, page } = await open(t, { url: s.url('/'), extraArgs: ['--themes'] });
  await page.mouse.move(700, 500);
  await mcp.tool('apply_theme', { theme: 'sweater' });
  await until(async () => await dressed(page) > 5, 'dressed');
  const look = (sel) => page.evaluate((q) => { const e = q === '#row' ? document.querySelector(q).shadowRoot.querySelector('p') : document.querySelector(q), c = getComputedStyle(e); return [c.color, c.backgroundColor].join(); }, sel);
  const rest = () => new Promise((r) => setTimeout(r, 700));
  const light = (c) => c.match(/\d+/g).slice(0, 3).reduce((n, v) => n + +v, 0) / 3;
  for (const sel of ['#fades', '#plain', '#menu', '#row']) {
    const before = await look(sel);
    await page.hover(sel);
    await rest();
    if (sel === '#menu') { await page.click(sel); await rest(); }
    const [text, behind] = (await look(sel)).split(/,(?=rgb)/);
    assert.ok(light(text) - light(behind) > 80, `${sel}: light text on the site's dark hover colour, in wool: ${text} on ${behind}`);
    assert.notEqual(behind, 'rgb(0, 60, 200)', `${sel}: dyed`);
    await page.mouse.move(700, 500);
    await until(async () => await look(sel) === before, `${sel}: as before once the pointer has left`);
    await page.evaluate(() => document.activeElement.blur());
  }
  for (const [sel, on, off] of [['#field', () => page.focus('#field'), () => page.evaluate(() => document.activeElement.blur())], ['#ticked', () => page.check('#tick'), () => page.uncheck('#tick')]]) {
    const before = await look(sel);
    await on();
    await until(async () => await look(sel) !== before, `${sel} changes`);
    await off();
    await until(async () => await look(sel) === before, `${sel} changes back`);
  }
  // A component that sets its own sheets.
  const row = await look('#row');
  await page.evaluate(() => { const r = document.getElementById('row').shadowRoot; r.adoptedStyleSheets = [new CSSStyleSheet()]; r.append(document.createElement('i')); });
  await until(async () => await look('#row') === row, 'a component setting its own sheets');
  assert.equal(await page.evaluate(() => document.querySelectorAll('[data-morph-yarn~=still]').length), 0);
  await mcp.tool('remove_lens');
  assert.equal(await dressed(page), 0);
});

test('long menus and lists are followed too', async (t) => {
  const s = await serve(t, { '/': `<!doctype html><title>Page</title><style>
      #menu { width: 200px; height: 40px } #menu ul { display: none; background: rgb(17, 17, 17); margin: 0 } #menu:hover ul { display: block } #menu a { color: rgb(238, 238, 238) }
      #tick:checked + label { background: rgb(0, 60, 200); color: rgb(255, 255, 255) }
    </style><div id="menu">Menu<ul>${'<li><a href="#">Link</a></li>'.repeat(230)}</ul></div>
    <main style="position: absolute; left: 400px; top: 0"><input type="checkbox" id="tick"><label id="ticked">On</label>${'<i>x</i>'.repeat(300)}</main>` });
  const { mcp, page } = await open(t, { url: s.url('/'), extraArgs: ['--themes'] });
  await page.mouse.move(300, 500);
  await mcp.tool('apply_theme', { theme: 'sweater' });
  await until(async () => await dressed(page) > 300, 'dressed');
  const look = (sel) => page.evaluate((q) => { const c = getComputedStyle(document.querySelector(q)); return [c.color, c.backgroundColor].join(); }, sel);
  const light = (c) => c.match(/\d+/g).slice(0, 3).reduce((n, v) => n + +v, 0) / 3;
  await page.mouse.move(20, 10);
  await until(async () => light((await look('#menu li:last-child a')).split(/,(?=rgb)/)[0]) - light((await look('#menu ul')).split(/,(?=rgb)/)[1]) > 80, 'light links on the dark menu, down to the last');
  assert.ok(light((await look('#menu ul')).split(/,(?=rgb)/)[1]) < 90, 'a dark menu stays dark');
  await page.mouse.move(300, 500);
  const before = await look('#ticked');
  await page.evaluate(() => document.getElementById('tick').click());
  await until(async () => await look('#ticked') !== before, 'ticked');
  await page.evaluate(() => document.getElementById('tick').click());
  await until(async () => await look('#ticked') === before, 'and unticked');
});

test('text being edited gets no marks, and a page that answers ours is left in peace', async (t) => {
  const s = await serve(t, { '/': `<!doctype html><title>Page</title>
    <div id="editor" contenteditable><p>My <b>words</b></p></div><div id="later"><p>Not yet</p></div><div id="box"><p>Redrawn</p></div>
    <script>
      window.seen = []; window.redrawn = 0;
      new MutationObserver((l) => seen.push(...l.map((r) => r.attributeName))).observe(document.getElementById('editor').firstChild, { attributes: true, subtree: true });
      const box = document.getElementById('box');
      new MutationObserver((l) => { if (l.some((r) => r.type === 'attributes')) { redrawn++; box.innerHTML = '<p>Redrawn</p>'; } }).observe(box, { attributes: true, subtree: true });
    </script>` });
  const { mcp, page } = await open(t, { url: s.url('/'), extraArgs: ['--themes'] });
  await mcp.tool('apply_theme', { theme: 'sweater' });
  await until(async () => await dressed(page) > 1, 'dressed');
  await page.click('#editor');
  await page.keyboard.type('new ');
  await new Promise((r) => setTimeout(r, 1000));
  assert.doesNotMatch(await page.evaluate(() => document.getElementById('editor').innerHTML), /morph/);
  assert.deepEqual(await page.evaluate(() => seen), [], 'not even for a moment');
  // It gives up answering back, sooner or later depending on the computer.
  let more;
  for (let i = 0; i < 6; i++) {
    const n = await page.evaluate(() => redrawn);
    await new Promise((r) => setTimeout(r, 2000));
    more = (await page.evaluate(() => redrawn)) - n;
    if (more < 30) break;
  }
  assert.ok(more < 30, `still ${more} redraws in two seconds`);
  await until(() => page.evaluate(() => /morph/.test(document.getElementById('later').innerHTML)), 'ordinary text is dressed');
  await page.evaluate(() => { document.getElementById('later').contentEditable = 'true'; });
  await until(() => page.evaluate(() => !/morph/.test(document.getElementById('later').innerHTML)), 'until it can be edited');
});

test('the same fields are private as for snapshots', async (t) => {
  const names = JSON.parse(readFileSync(new URL('../fixtures/field-names.json', import.meta.url), 'utf8'));
  const s = await serve(t, { '/': `<!doctype html><title>Page</title>${[...names.secret, ...names.plain].map((n) => `<input name="${n}">`).join('')}` });
  const { mcp, page } = await open(t, { url: s.url('/'), extraArgs: ['--themes'] });
  await mcp.tool('apply_theme', { theme: 'sweater' });
  await until(async () => await dressed(page) > 3, 'dressed');
  assert.deepEqual(await page.evaluate((y) => [...document.querySelectorAll(`input${y}`)].map((e) => e.name), YARN), names.plain);
});

test('taken off while a long page is still being dressed', async (t) => {
  const s = await serve(t, { '/': `<!doctype html><title>Long</title><h1>Title</h1>${'<p>One <b>two</b> <i>three</i></p>'.repeat(20000)}<p id="end">End</p>` });
  const { mcp, page } = await open(t, { url: s.url('/'), extraArgs: ['--themes'] });
  const original = await html(page);
  await mcp.tool('apply_theme', { theme: 'sweater', observe: 'none' });
  assert.equal(await page.evaluate(() => document.getElementById('end').hasAttribute('data-morph-yarn')), false, 'not finished yet, or this tests nothing');
  assert.ok(await dressed(page) > 0);
  await mcp.tool('remove_lens', { observe: 'none' });
  await new Promise((r) => setTimeout(r, 1500));
  assert.equal(await dressed(page), 0, 'nothing goes on afterwards');
  assert.ok(await html(page) === original, 'taken off exactly');
});
