// Page remixing, bite L1 (docs/design/lenses.md): apply_lens restyles, hides,
// moves and retitles; remove_lens puts back exactly what was there. The
// fixture's CSP blocks inline styles and scripts, as many real sites do.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { FIXTURES, launchMorph, serveFixtures, connectBridge } from '../lib/harness.js';

// Without ad lists, whose hiding rules are a style list of Morph's too.
const NO_LISTS = `--adblock-lists=${FIXTURES}/filters-none`;

async function setup(t, extraArgs = []) {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('lens.html'), loopback: true, extraArgs });
  t.after(() => morph.close());
  const mcp = await connectBridge(morph);
  t.after(() => mcp.close());
  // Playwright is the independent witness of what the page really looks like.
  const pw = await morph.connectPlaywright();
  t.after(() => pw.close());
  const page = pw.contexts()[0].pages().find((p) => p.url().includes('lens.html'));
  const { snapshot } = await mcp.tool('snapshot');
  return { site, mcp, page, snapshot };
}
const ref = (s, re) => s.split('\n').find((l) => re.test(l)).match(/ref=(e\d+)/)[1];
const background = (page) => page.evaluate(() => getComputedStyle(document.body).backgroundColor);
const items = (page, sel) => page.evaluate((s) => [...document.querySelectorAll(s)].map((l) => l.textContent), sel);
const html = (page) => page.evaluate(() => document.body.innerHTML);

test('restyle, hide, move and retitle, then undo to exactly the original without a reload', async (t) => {
  const { mcp, page, snapshot, site } = await setup(t);
  await mcp.tool('type', { ref: ref(snapshot, /textbox "Note"/), text: 'keep me' });
  const original = await html(page);
  const loads = site.requests.length;

  const on = await mcp.tool('apply_lens', {
    css: 'body { background: rgb(1, 2, 3) !important }',
    changes: [
      { do: 'hide', selector: '#promo' },
      { do: 'text', selector: 'h1', text: 'My paper' },
      { do: 'move', selector: '#stories li', contains: 'ai', to: 'end', target: '#stories' },
    ],
  });
  assert.match(on.digest, /^remixed: 1 css rule, 3 elements changed/);
  assert.deepEqual(on.unmatched, []);
  assert.equal(await background(page), 'rgb(1, 2, 3)');
  assert.deepEqual(await items(page, '#stories li'), ['First story', 'Third story', 'Second story about AI']);
  const during = await mcp.tool('snapshot');
  assert.equal(during.remixed, true);
  assert.match(during.snapshot, /My paper/);
  assert.doesNotMatch(during.snapshot, /Buy a subscription|Daily/);

  await mcp.tool('apply_lens', { css: 'body { background: rgb(4, 5, 6) !important }', changes: [{ do: 'text', selector: 'h1', text: 'Again' }] });
  assert.equal(await background(page), 'rgb(4, 5, 6)', 'a second lens stacks on the first');

  const off = await mcp.tool('remove_lens');
  assert.match(off.digest, /^remix removed( ·|$)/);
  assert.equal(await html(page), original, 'the page is exactly as it was');
  assert.equal(await background(page), 'rgb(255, 255, 255)');
  assert.equal(await page.inputValue('input[name=note]'), 'keep me', 'typed text survives');
  assert.equal(site.requests.length, loads, 'nothing was loaded again');
  await page.click('h1 em');
  assert.equal(await page.title(), 'em still works', "the site's own elements came back, listeners and all");
  assert.equal((await mcp.tool('snapshot')).remixed, false);
  assert.match((await mcp.tool('remove_lens')).digest, /this page isn't remixed/);
});

test('changes can start from a ref, and a move can carry the rows that belong together', async (t) => {
  const { mcp, page, snapshot } = await setup(t);
  await mcp.tool('apply_lens', { changes: [
    { do: 'hide', ref: ref(snapshot, /link "Link one"/), closest: 'li' },
    { do: 'hide', selector: '#stubborn' },
    { do: 'move', selector: '#rows tr', contains: 'Row A', with_next: 1, to: 'end', target: '#rows' },
  ] });
  assert.equal(await page.evaluate(() => document.getElementById('stubborn').offsetParent), null, "beats the site's own !important");
  assert.deepEqual(await page.evaluate(() => [...document.querySelectorAll('#links li')].map((l) => l.offsetParent !== null)), [false, true]);
  assert.deepEqual(await items(page, '#rows tr'), ['Row B', 'B details', 'Row A', 'A details']);
  await mcp.tool('remove_lens');
  assert.deepEqual(await items(page, '#rows tr'), ['Row A', 'A details', 'Row B', 'B details']);
});

test('what matched nothing is reported, not passed over in silence', async (t) => {
  const { mcp } = await setup(t);
  const r = await mcp.tool('apply_lens', { css: '.no-such-thing { color: red } h1:hover { color: red }', changes: [{ do: 'hide', selector: '.sidebar' }] });
  assert.deepEqual(r.unmatched, ['.no-such-thing', 'hide .sidebar']);
  assert.match(r.digest, /matched nothing: \.no-such-thing; hide \.sidebar/);
});

test('a lens cannot change what a control says or does, and a refusal changes nothing at all', async (t) => {
  const { mcp, page } = await setup(t);
  const original = await html(page);
  const first = { do: 'text', selector: 'h1', text: 'changed' };
  for (const [args, why] of [
    [{ changes: [first, { do: 'text', selector: 'form button', text: 'Cancel' }] }, /what a link, button or form field says/],
    [{ changes: [first, { do: 'text', selector: '#links', text: 'x' }] }, /what a link, button or form field says/],
    [{ changes: [first, { do: 'text', selector: '#player', text: 'x' }] }, /has a frame or player inside/],
    [{ changes: [first, { do: 'text', selector: 'label', text: 'x' }] }, /what a link, button or form field says/],
    [{ changes: [first, { do: 'move', selector: 'input[name=pw]', to: 'end', target: 'body' }] }, /into or out of a link, button or form field/],
    [{ changes: [first, { do: 'move', selector: 'form button', to: 'end', target: 'body' }] }, /into or out of a form/],
    [{ changes: [first, { do: 'move', selector: '#count', to: 'end', target: 'form' }] }, /into or out of a form/],
    [{ changes: [first, { do: 'move', selector: 'ul', to: 'start', target: '#stories li' }] }, /into itself/],
    // Text can't get into a control from elsewhere, nor its own words out.
    [{ changes: [first, { do: 'move', selector: 'h1', to: 'start', target: '#del' }] }, /into or out of a link, button/],
    [{ changes: [first, { do: 'move', selector: 'h1', to: 'before', target: '#del b' }] }, /into or out of a link, button/],
    [{ changes: [first, { do: 'move', selector: '#del b', to: 'end', target: 'body' }] }, /into or out of a link, button/],
    [{ changes: [first, { do: 'hide', selector: '#del b' }] }, /hide the whole control/],
    [{ changes: [first, { do: 'text', selector: '#danger', text: 'x' }] }, /names a link, button/],
    [{ changes: [first, { do: 'move', selector: 'h1', to: 'end', target: '#danger' }] }, /into or out of a link, button/],
    [{ changes: [first, { do: 'hide', selector: '#danger' }] }, /what a link, button or form field says/],
    // Web components keep their button in a shadow root.
    [{ changes: [first, { do: 'text', selector: '#wc', text: 'Cancel' }] }, /what a link, button or form field says/],
    [{ changes: [first, { do: 'move', selector: 'h1', to: 'end', target: '#wc' }] }, /into or out of a link, button/],
    // Nor can CSS draw it there.
    ...[
      '#del::before { content: "Cancel" }',
      '#del::before { content: "O" } #del::after { content: "K" }',
      '#del::before { content: var(--x) }',
      'body { & #del::before { content: "Cancel" } }',
      '@keyframes k { from, to { content: "Cancel" } } #del::before { content: ""; animation: k 1s infinite }',
      '#del::before { content: counter(x, upper-alpha) }',
      '#del b { counter-set: list-item 42150614 }',
      '#del b { counter-reset: x 5 }',
      '#del b { counter-increment: x 5 }',
      '#del b { display: list-item; list-style: inside upper-alpha }',
      '#del { display: list-item; list-style-type: "Cancel" }',
      '#del { display: list-item; --x: "Cancel "; list-style: inside var(--x) }',
      '#del { display: list-item; list-style: inside var(--from-the-site) }',
      '#del { display: list-item; list-style-type: --f() }',
      '@function --f() { result: "Cancel " } #del { color: red }',
      '@property --x { syntax: "*"; inherits: true; initial-value: "Cancel" }',
      '@counter-style c { system: cyclic; symbols: "Cancel" }',
      '@font-face { font-family: x; src: local("y") }',
      ':root { --label: "Cancel" }',
      '#del { quotes: "Cancel" "" }',
      '#del { all: var(--x) }',
      '#del { text-overflow: "Cancel" }',
      '#del { direction: rtl; unicode-bidi: bidi-override }',
      // Values that read the page, or that we don't know.
      'input { field-sizing: content }',
      'input { width: calc(sibling-index() * 1px) }',
      'input { width: if(style(--x: 1): 1px; else: 2px) }',
      'input { width: --f(1px) }',
      // var() in a shorthand hides the rest from the longhands.
      'p { margin: var(--e,) calc(sibling-index() * 1px) }',
      'p { background: var(--e) if(style(--x: 1): red; else: blue) }',
      // Layers could outrank Morph's own rules.
      '@layer x { script { display: block !important } }',
    ].map((css) => [{ changes: [first], css }, /CSS may not/]),
    [{ changes: [first, { do: 'hide', selector: 'p[' }] }, /not a valid selector/],
    [{ changes: [{ do: 'eval', selector: 'h1' }] }, /hide, move or text/],
    [{ changes: [first], css: '#del::before { content: attr(title) }' }, /read attributes/],
    [{ changes: [first], css: 'input[name=pw] { width: calc(\\61 ttr(value type(<number>)) * 1px) !important }' }, /read attributes/],
    [{ changes: [first], observe: 'bogus' }, /unknown observe value/],
    [{ css: 'h1 { color: red }', changes: first }, /must be a list/],
  ]) {
    await assert.rejects(mcp.tool('apply_lens', args), why, JSON.stringify(args));
    assert.equal(await html(page), original, JSON.stringify(args));
  }
  assert.equal(await background(page), 'rgb(255, 255, 255)');
});

test('ordinary styling still works: variables, fonts, nesting, animations, gradients', async (t) => {
  const { mcp, page } = await setup(t);
  await mcp.tool('apply_lens', { css: `
    :root { --bg: rgb(9, 9, 9); }
    body { background: var(--bg) !important; font: 18px/1.5 "Georgia", serif; & h1 { color: red; } }
    @media (min-width: 1px) { h1::before { content: ""; display: block; height: 3px; background: linear-gradient(90deg, red, var(--bg)); } li { list-style: square inside; } }
    @keyframes fade { from { opacity: 0 } to { opacity: 1 } }
    h1 { animation: fade 1ms; display: grid; grid-template-areas: "a b"; text-overflow: ellipsis; }` });
  assert.equal(await background(page), 'rgb(9, 9, 9)');
  assert.equal(await page.evaluate(() => getComputedStyle(document.querySelector('h1'), '::before').height), '3px');
});

test('a call that is refused, or matches nothing, does not count as a remix', async (t) => {
  const { mcp, page } = await setup(t, [NO_LISTS]);
  await assert.rejects(mcp.tool('apply_lens', { changes: [{ do: 'hide', selector: '#promo' }, { do: 'text', selector: '#del', text: 'x' }] }));
  assert.equal(await page.evaluate(() => document.adoptedStyleSheets.length), 0, 'nothing stays behind');
  assert.match((await mcp.tool('remove_lens')).digest, /this page isn't remixed/);
  await mcp.tool('apply_lens', { changes: [{ do: 'hide', selector: '.nope' }] });
  assert.equal((await mcp.tool('snapshot')).remixed, false);
  assert.equal(await page.evaluate(() => document.adoptedStyleSheets.length), 0, 'nor after matching nothing');
});

test('a lens loads nothing, and the clicks after it still work', async (t) => {
  const { site, mcp, page, snapshot } = await setup(t);
  const before = site.requests.length;
  for (const css of [`body { background: url(${site.other('leak')}) }`, `body { background: \\75 rl(${site.other('leak')}) }`, `@import "${site.other('leak')}";`]) {
    await assert.rejects(mcp.tool('apply_lens', { css }), /can't load anything/);
  }
  await mcp.tool('apply_lens', { css: 'body { background: linear-gradient(#eee, #ddd) }', changes: [{ do: 'move', selector: '#count', to: 'start', target: 'body' }] });
  await mcp.tool('click', { ref: ref(snapshot, /button "Clicked 0 times"/) });
  assert.deepEqual(await items(page, '#count'), ['Clicked 1 times']);
  await mcp.tool('remove_lens');
  assert.deepEqual(await items(page, '#count'), ['Clicked 1 times'], "the site's own change stays");
  assert.equal(site.requests.length, before);
});

test('text that only shows because of the remix stays reported as hidden', async (t) => {
  const { mcp, page, snapshot } = await setup(t);
  assert.doesNotMatch(snapshot, /Planted/);
  const dark = 'body { background: rgb(0, 0, 0) !important; color: rgb(255, 255, 255) !important }';
  // Each way of planting invisible text, brought into view by the lens.
  await mcp.tool('apply_lens', { css: `${dark} #gone { display: block !important } #invisible { visibility: visible !important }` });
  const { snapshot: on } = await mcp.tool('snapshot');
  assert.doesNotMatch(on, /Planted/);
  assert.match(on, /First story/, 'ordinary text is not caught up in it');
  assert.match((await mcp.tool('snapshot', { hidden: true })).snapshot, /hidden-text[\s\S]*Planted/);
  // Planted while the lens is already on.
  await page.evaluate(() => { const p = document.createElement('p'); p.textContent = 'Later trap'; document.getElementById('bait').after(p); p.id = 'bait'; });
  assert.doesNotMatch((await mcp.tool('snapshot')).snapshot, /Later trap/);
  // Moved out of an invisible place.
  await mcp.tool('remove_lens');
  await mcp.tool('apply_lens', { changes: [{ do: 'move', selector: '#menu p', to: 'start', target: 'body' }] });
  assert.doesNotMatch((await mcp.tool('snapshot')).snapshot, /Menu opened/);
  await mcp.tool('remove_lens');
  // What the page itself opens is ordinary, lens or not.
  await mcp.tool('apply_lens', { css: dark });
  await page.evaluate(() => { document.getElementById('menu').hidden = false; });
  assert.match((await mcp.tool('snapshot')).snapshot, /Menu opened by the page/);
});

test('text that became hard to read is reported, inside the fence', async (t) => {
  const { mcp } = await setup(t);
  const fine = await mcp.tool('apply_lens', { css: 'body { background: rgb(20, 20, 20) !important; color: rgb(230, 230, 230) !important } #fades, a, #promo { color: rgb(230, 230, 230) !important; background: none !important }' });
  assert.equal(fine.hard_to_read, undefined, JSON.stringify(fine.hard_to_read));
  await mcp.tool('remove_lens');
  // Dark background, but the text keeps its dark colour. One of them would
  // take 5 s to fade there, and still counts now.
  const r = await mcp.client.callTool({ name: 'apply_lens', arguments: { css: 'body { background: rgb(20, 20, 20) !important } #fades { color: rgb(21, 21, 21) !important }' } });
  const worst = r.structuredContent.hard_to_read;
  assert.ok(worst.count > 5, JSON.stringify(worst));
  assert.ok(worst.worst.some((w) => w.text === 'Fading text' && w.contrast < 1.2), JSON.stringify(worst));
  assert.ok(r.structuredContent.trust.untrusted.includes('hard_to_read'));
  const [head, ...rest] = r.content[0].text.split('\n');
  assert.match(head, /pieces of text became hard to read/);
  assert.doesNotMatch(head, /Fading text/);
  assert.match(rest.join('\n'), /<<<page nonce=\w+>>>\n# hard to read[\s\S]*contrast 1: Fading text/);
  // Still wrong after the next call, so still reported; gone once it's fixed.
  const next = await mcp.tool('apply_lens', { css: 'h1 { font-size: 30px }' });
  assert.ok(next.hard_to_read.worst.some((w) => w.text === 'Fading text'));
  const fixed = await mcp.tool('apply_lens', { css: 'body, body *, #fades { color: rgb(230, 230, 230) !important; background: rgb(20, 20, 20) !important }' });
  assert.equal(fixed.hard_to_read, undefined, JSON.stringify(fixed.hard_to_read));
});

test("the page's scripts and head stay off screen, whenever a rule starts to match", async (t) => {
  const { mcp, page } = await setup(t);
  const off = () => page.evaluate(() => [...document.querySelectorAll('script, head, style, input[type=hidden]')].every((e) => getComputedStyle(e).display === 'none'));
  await mcp.tool('apply_lens', { css: 'html script, html head, html head *, #x#x#x script, input { display: block !important }' });
  assert.ok(await off(), 'straight away');
  // A rule that matches only after a later call, or once the page changes.
  await mcp.tool('apply_lens', { css: 'body:has(#promo[data-morph-hide]) script, body:has(#later) script { display: block !important }' });
  await mcp.tool('apply_lens', { changes: [{ do: 'hide', selector: '#promo' }] });
  assert.ok(await off(), 'after a second call');
  await page.evaluate(() => { const d = document.createElement('div'); d.id = 'later'; document.body.append(d); });
  assert.ok(await off(), 'after the page changed');
  assert.doesNotMatch((await mcp.tool('snapshot')).snapshot, /csrfToken/);
});

test('planted text is caught in web components, behind clipping and in large numbers', async (t) => {
  const { mcp, page } = await setup(t);
  const plant = (body) => page.evaluate(body);
  await plant(() => {
    const add = (html, mode) => { const d = document.createElement('div'); if (mode) d.attachShadow({ mode }).innerHTML = html; else d.innerHTML = html; document.body.append(d); };
    add('<p>Trap in an open root</p>', 'open'); add('<p>Trap in a closed root</p>', 'closed');
    add('<p>Visible in a closed root</p>', 'closed');
    document.body.lastChild.id = 'shown'; // coloured below, so it's really visible
    add('<p class="clip" id="c1">Trap clipped</p><p class="clip" id="c2">Trap in a tiny box</p><p class="clip" id="c3">Trap nearly transparent</p>');
    const s = new CSSStyleSheet();
    s.replaceSync('body > div { color: rgb(255, 255, 255); } #shown { color: rgb(200, 0, 0); } .clip { color: rgb(200, 0, 0); } #c1 { clip-path: inset(50%); } #c2 { width: 1px; height: 1px; overflow: hidden; white-space: nowrap; } #c3 { opacity: 0.01; }');
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, s];
  });
  await mcp.tool('apply_lens', { css: 'body { background: rgb(0, 0, 0) !important } #c1 { clip-path: none !important } #c2 { width: auto !important; height: auto !important } #c3 { opacity: 1 !important }' });
  const on = (await mcp.tool('snapshot')).snapshot;
  assert.doesNotMatch(on, /Trap/);
  assert.match(on, /Visible in a closed root/, 'only what was hidden is held back');
  // Too many to check one by one: then all text counts as hidden.
  await plant(() => { for (let i = 0; i < 2100; i++) { const p = document.createElement('p'); p.textContent = i === 2050 ? 'Trap in the crowd' : `Decoy ${i}`; p.style = ''; document.getElementById('shown').before(p); p.id = 'bait'; } });
  assert.doesNotMatch((await mcp.tool('snapshot')).snapshot, /Trap/);
  await mcp.tool('remove_lens');
const now = (await mcp.tool('snapshot')).snapshot;
  await assert.rejects(mcp.tool('apply_lens', { changes: [{ do: 'hide', ref: ref(now, /button "Delete all"/) }] }), /parts of a web component can't be changed/);
});

test('headings, links, buttons, pictures and cells brought into view are not reported as ordinary either', async (t) => {
  const { mcp, page } = await setup(t);
  await page.evaluate(() => {
    const d = document.createElement('div');
    d.id = 'pl'; d.hidden = true;
    d.innerHTML = '<h2>PLANT head</h2><a href="#x">PLANT link</a><button>PLANT btn</button><img alt="PLANT alt" width="20" height="20"><img title="PLANT title" width="20" height="20">'
      + '<input placeholder="PLANT ph" aria-label="PLANT label" value="PLANT value"><select><option>PLANT opt</option></select><table><tr><td>PLANT cell</td><td>PLANT cell 2</td></tr></table><ul><li>PLANT item</li></ul><details><summary>PLANT sum</summary></details>';
    const w = document.createElement('div');
    w.id = 'white';
    w.innerHTML = '<h2>PLANT white head</h2><a href="#y">PLANT white link</a><table><tr><td>PLANT white cell</td></tr></table>';
    const seen = document.createElement('div');
    seen.innerHTML = '<h2>Ordinary heading</h2><a href="#z">Ordinary link</a><img alt="Ordinary picture" width="20" height="20">';
    document.body.append(d, w, seen);
    const s = new CSSStyleSheet(); s.replaceSync('#white, #white * { color: rgb(255, 255, 255); }');
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, s];
  });
  await mcp.tool('apply_lens', { css: 'body { background: rgb(0, 90, 0) !important } #pl { display: block !important }' });
  for (const mode of ['full', 'interactive']) {
    const { snapshot } = await mcp.tool('snapshot', { mode });
    assert.doesNotMatch(snapshot, /PLANT/, mode);
    assert.match(snapshot, /button "\(hidden on the original page\)" ref=/, `${mode}: still there to act on`);
    assert.match(snapshot, /link "Ordinary link"/, mode);
  }
  const { snapshot } = await mcp.tool('snapshot');
  assert.match(snapshot, /heading "Ordinary heading"/);
  assert.match(snapshot, /Ordinary picture/);
  const listed = (await mcp.tool('snapshot', { hidden: true })).snapshot.split('hidden-text')[1];
  for (const w of ['head', 'link', 'btn', 'alt', 'white head', 'white cell']) assert.match(listed, new RegExp(`PLANT ${w}`), w);
});

test('no kind of change launders what was hidden', async (t) => {
  const { mcp, page } = await setup(t);
  await page.evaluate(() => {
    const d = document.createElement('div');
    d.innerHTML = '<div id="attic" hidden><img alt="PLANT alt" width="20" height="20"><a href="#x" aria-label="PLANT link">x</a><h2 aria-label="PLANT head">x</h2><p id="deep">PLANT text</p><span id="closed"></span></div>'
      + '<p id="gate">Gate</p><p id="behind">PLANT behind a gate</p><p id="empty">Full</p><p id="after">PLANT after empty</p>';
    document.body.append(d);
    document.getElementById('closed').attachShadow({ mode: 'closed' }).innerHTML = '<p>PLANT closed</p>';
    const s = new CSSStyleSheet();
    s.replaceSync('#gate + #behind { display: none } #empty:not(:empty) + #after { visibility: hidden }');
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, s];
  });
  const clean = async (why) => assert.doesNotMatch((await mcp.tool('snapshot')).snapshot, /PLANT/, why);
  await mcp.tool('apply_lens', { changes: [{ do: 'move', selector: '#attic > *', to: 'start', target: 'body' }] });
  await clean('moved out, names and all');
  await mcp.tool('remove_lens');
  await mcp.tool('apply_lens', { css: '#attic { display: block !important }' });
  await clean('shown first');
  await mcp.tool('apply_lens', { changes: [{ do: 'move', selector: '#attic > *', to: 'end', target: 'body' }] });
  await clean('then moved');
  await mcp.tool('remove_lens');
  // The site's own rules let go of it when something else changes.
  await mcp.tool('apply_lens', { changes: [{ do: 'move', selector: '#gate', to: 'start', target: 'body' }, { do: 'text', selector: '#empty', text: '' }] });
  assert.equal(await page.evaluate(() => getComputedStyle(document.getElementById('behind')).display), 'block');
  await clean('a neighbour moved, another emptied');
  assert.match((await mcp.tool('snapshot')).snapshot, /First story/);
});

test('reading a remixed page does not disturb it: scroll, inner scroll, animations', async (t) => {
  const { mcp, page } = await setup(t);
  await page.evaluate(() => {
    const d = document.createElement('div');
    d.innerHTML = `<div id="box" style="height: 60px; overflow: auto">${'<p>Line in a box</p>'.repeat(20)}</div>${'<p>Long page</p>'.repeat(60)}`;
    document.getElementById('stories').after(d);
    document.getElementById('box').style.cssText = 'height: 60px; overflow: auto';
  });
  await mcp.tool('apply_lens', { css: 'body { font-size: 40px !important } @keyframes spin { to { rotate: 1turn } } h1 { animation: spin 100s linear infinite }' });
  const where = () => page.evaluate(() => [scrollY, document.getElementById('box').scrollTop, document.querySelector('h1').getAnimations()[0]?.currentTime]);
  await page.evaluate(() => {
    scrollTo(0, 1e6); document.getElementById('box').scrollTop = 1e6;
    document.querySelector('h1').getAnimations()[0].currentTime = 50000;
  });
  const [y, box] = await where();
  assert.ok(y > 1000 && box > 300, `${y} ${box}`);
  const same = async (what) => {
    const [y2, box2, time] = await where();
    assert.deepEqual([y2, box2], [y, box], what);
    assert.ok(time >= 50000, `${what}: the animation went on (${time})`);
  };
  await mcp.tool('snapshot');
  await same('after a snapshot');
  await mcp.tool('apply_lens', { css: 'h1 { color: red }', observe: 'none' });
  await same('after another call');
  await mcp.tool('apply_lens', { changes: [{ do: 'text', selector: 'h1', text: 'Same length' }] });
  await same('after a change');
});

test('deeply nested pages work: a remixed snapshot and a picture', async (t) => {
  const { mcp, page } = await setup(t);
  await page.evaluate(() => {
    let at = document.body;
    for (let i = 0; i < 400; i++) { const d = document.createElement('div'); at.append(d); at = d; }
    at.innerHTML = '<p>Way down</p><input type="password" value="x">';
  });
  await mcp.tool('apply_lens', { css: 'h1 { color: red }' });
  const started = Date.now();
  assert.match((await mcp.tool('snapshot')).snapshot, /First story[\s\S]*Way down/);
  await mcp.tool('screenshot');
  assert.ok(Date.now() - started < 10000, `${Date.now() - started} ms`);
});

test('a remixed page brought back by Back is still known to be remixed', async (t) => {
  const { site, mcp, page } = await setup(t);
  await mcp.tool('apply_lens', { css: 'body { background: rgb(0, 0, 0) !important } #gone { display: block !important }' });
  await mcp.tool('navigate', { url: site.url('hello.html') });
  assert.equal((await mcp.tool('snapshot')).remixed, false);
  await mcp.tool('apply_lens', { css: 'body { color: red }' });
  await page.goBack({ waitUntil: 'commit' });
  const back = await mcp.tool('snapshot');
  const black = (await background(page)) === 'rgb(0, 0, 0)';
  assert.equal(back.remixed, black, 'says what is on screen, whether or not Chromium kept the page');
  assert.doesNotMatch(back.snapshot, /Planted/);
  if (black) assert.match((await mcp.tool('remove_lens')).digest, /^remix removed/);
});

test('what matched cannot be used to spell out a password, a token or unseen text', async (t) => {
  const { mcp, page } = await setup(t);
  const no = /can't test the (value|content) attribute|only the whole (data-key|href|src) attribute/;
  for (const sel of [
    'input[type=password][value^="h"]', '[value]', '[VALUE*="unt" i]', '[*|value^=h]', '[\\76 alue^="h"]', '[ value = "hunter2" ]',
    'body:has(input[value^="h"])', ':is(p, [value$="2"])', '[title="]"][value^=h]', 'meta[content^="tok"]', '[data-key^="se"]', ':not(.a\\"b)[value^="h"]', '.\\\\\\"[value^="h"]', ':not(#\\22 x)[value^="h"]', ':not([title="\\""])[value^="h"]', 'a[href*="o"]', 'img[src^="h"]',
  ]) {
    await assert.rejects(mcp.tool('apply_lens', { css: `${sel} { color: red }` }), no, `css ${sel}`);
    await assert.rejects(mcp.tool('apply_lens', { css: `body { & ${sel} { color: red } }` }), no, `nested ${sel}`);
    for (const change of [{ do: 'hide', selector: sel }, { do: 'hide', selector: 'h1', closest: sel }, { do: 'move', selector: 'h1', to: 'end', target: sel }]) {
      await assert.rejects(mcp.tool('apply_lens', { changes: [change] }), no, JSON.stringify(change));
    }
  }
  await assert.rejects(mcp.tool('apply_lens', { css: '@scope (input[value^="h"]) { p { color: red } }' }), no);
  await assert.rejects(mcp.tool('apply_lens', { changes: [{ do: 'hide', selector: 'p {} [value^=h]' }] }), /not a valid selector/);
  // "contains" sees only the page's text, not scripts or what's typed.
  // (Text straight inside a web component's root has no parent element.)
  await page.evaluate(() => { document.getElementById('card').shadowRoot.append('loose text'); });
  const r = await mcp.tool('apply_lens', { changes: [{ do: 'hide', selector: 'script', contains: 'customElements' }, { do: 'hide', selector: 'textarea', contains: 'draft' }] });
  assert.equal(r.unmatched.length, 2, JSON.stringify(r.unmatched));
  // Ordinary attribute selectors still work.
  const ok = await mcp.tool('apply_lens', { css: 'a[href="#one"] { color: red } [data-key="secret-key"] { color: red } [data-key] { color: red } [class*="none"] { color: red } .md\\:flex { color: red }' });
  assert.deepEqual(ok.unmatched, ['[class*="none"]', '.md\\:flex']);
});

test('undo carries on past what the page rearranged, and keeps text the page edited in place', async (t) => {
  const { mcp, page } = await setup(t);
  await mcp.tool('apply_lens', { changes: [
    { do: 'text', selector: 'h1', text: 'Mine' },
    { do: 'hide', selector: '#promo' },
    { do: 'move', selector: '#links', to: 'start', target: 'body' },
  ] });
  await page.evaluate(() => {
    document.querySelector('h1').firstChild.data = 'Edited in place';
    const wrap = document.getElementById('links'); wrap.append(...[...document.body.childNodes].filter((n) => n !== wrap));
    document.documentElement.append(wrap); wrap.append(document.body); // the moved list now holds its old parent
  });
  assert.match((await mcp.tool('remove_lens')).digest, /^remix removed, except 2 changes/);
  assert.deepEqual(await items(page, 'h1'), ['Edited in place']);
  assert.equal(await page.evaluate(() => document.getElementById('promo').hasAttribute('data-morph-hide')), false, 'the rest was still undone');
  assert.match((await mcp.tool('remove_lens')).digest, /isn't remixed/);
});

test('undo leaves alone what the page changed since, and says so; navigating drops the lens', async (t) => {
  const { site, mcp, page } = await setup(t);
  await mcp.tool('apply_lens', { changes: [{ do: 'text', selector: 'h1', text: 'Mine' }, { do: 'hide', selector: '#promo' }] });
  await page.evaluate(() => { document.querySelector('h1').textContent = 'Newer headline'; });
  assert.match((await mcp.tool('remove_lens')).digest, /^remix removed, except 1 change the page has since overwritten/);
  assert.deepEqual(await items(page, 'h1'), ['Newer headline']);
  await mcp.tool('apply_lens', { css: 'body { background: rgb(1, 2, 3) !important }' });
  await mcp.tool('navigate', { url: site.url('lens.html?again') });
  assert.equal((await mcp.tool('snapshot')).remixed, false);
  assert.equal(await background(page), 'rgb(255, 255, 255)');
});
