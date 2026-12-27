// Dresses a page in the fabrics from yarn.js. Lab code: it's told which parts of
// a site are which (`wear({...selectors})`); the real theme has to work that out.
globalThis.wear = async function wear(site) {
  const Y = globalThis.Yarn, S = 2, t0 = performance.now(), took = {};
  const timed = async (k, f) => { const t = performance.now(); const r = await f(); took[k] = Math.round((took[k] || 0) + performance.now() - t); return r; };
  const url = async (cv) => URL.createObjectURL(await cv.convertToBlob());
  const all = (q) => (q ? [...document.querySelectorAll(q)] : []).filter((e) => e.getClientRects().length && e.offsetWidth > 8);
  const c = { ground: '#28503f', panel: '#eee3cd', ink: '#33261d', link: '#1f5673', pop: '#b23a35', trim: '#d9a441', pile: '#f3e4c8', side: '#c9d3cf', ...site.colors };
  Y.reseed(site.seed || 5);

  // The cloth everything is made from.
  const px = (cv) => `${cv.width / S}px ${cv.height / S}px`;
  const tile = async (cv) => `url(${await url(cv)}) 0 0 / ${px(cv)}`;
  const css = [];
  await timed('grounds', async () => {
    const knit = await tile(Y.stockinette({ cols: 12, rows: 14, sw: 30, sh: 23, color: c.ground, fuzz: 0.3 }));
    const cable = await tile(Y.cable({ sw: 20, sh: 15, color: c.header || c.pile }));
    const ribs = await tile(Y.rib({ sw: 22, sh: 18, color: c.ground }));
    const isle = Y.chart([
      'rrrrrrrrrrrrrrrr', 'wrwrwrwrwrwrwrwr', 'rrrrrrrrrrrrrrrr', 'nnnnnnnnnnnnnnnn', 'nnnnwnnnnnnngnnn', 'nwnnwnnwnnngggnn', 'nnwnwnwnnnnngnnn', 'nnnwwwnnnnngggnn', 'wwwwwwwwwnngggnn', 'nnnwwwnnnngggggn', 'nnwnwnwnnnngggnn', 'nwnnwnnwnngggggn', 'nnnnwnnnnngggggn', 'nnnnnnnnnnnnrnnn', 'nnnnnnnnnnnnnnnn', 'rrrrrrrrrrrrrrrr', 'wrwrwrwrwrwrwrwr', 'rrrrrrrrrrrrrrrr',
    ], { r: c.pop, w: c.pile, n: c.band || '#1f3350', g: '#6f9a63' }, { sw: 17, sh: 13 });
    const band = `url(${await url(isle)}) 0 ${site.bandTop || 0}px / ${px(isle)} repeat-x`;
    const panel = await tile(Y.fleece({ size: 320, color: c.panel }));
    const side = await tile(Y.fleece({ size: 320, color: c.side }));
    const field = await tile(Y.felt({ w: 200, h: 200, color: '#fbf5e6' }));
    const edge = async (color, trim, o) => `url(${await url(Y.patch(300, 300, color, trim, o))})`;
    const over = await edge(c.panel, c.edge || c.pop, { hollow: true, thick: 11, radius: 30 });
    const blanket = await edge(c.side, c.pop, { hollow: true, edge: 'blanket', radius: 22 });
    // A sewn-on piece: its cloth, and a stitched edge that sticks out past it.
    const sewn = (q, cloth, e, slice, out) => q && css.push(`:is(${q}){position:relative!important;isolation:isolate;background:none!important;border-color:transparent!important;box-shadow:none!important}
      :is(${q})::before{content:""!important;position:absolute!important;display:block!important;inset:-${out}px!important;width:auto!important;height:auto!important;z-index:-2;background:${cloth};border-radius:14px;margin:7px;opacity:1!important}
      :is(${q})::after{content:""!important;position:absolute!important;display:block!important;inset:-${out}px!important;width:auto!important;height:auto!important;z-index:-1;border:${slice / S}px solid transparent;border-image:${e} ${slice} round;pointer-events:none;background:none!important;opacity:1!important}`);
    css.push(`html{background:${site.bandTop ? band + ',' : ''}${knit}!important} body{background:none!important}
      ${site.clear ? `:is(${site.clear}){background:none!important;box-shadow:none!important;border-color:transparent!important}` : ''}
      ${site.header ? `:is(${site.header}){background:${cable}!important;border:0!important;box-shadow:0 7px 12px -3px #0009,inset 0 -5px 7px -4px #0006!important}` : ''}
      ${site.labels ? `:is(${site.labels}){background:${panel}!important;border-radius:8px;outline:1.5px dashed ${c.pop};outline-offset:-5px;padding:7px 13px!important;box-shadow:0 2px 5px #0008,0 0 0 1px #0002}` : ''}
      ${site.cuff ? `:is(${site.cuff}){background:${ribs}!important}` : ''}
      ${site.field ? `:is(${site.field}){background:${field}!important;color:${c.ink}!important;border:2px dashed ${c.pop}!important;border-radius:7px!important;box-shadow:inset 0 3px 5px #0005,0 1px 0 #fff6!important}` : ''}`);
    if (site.radio) css.push(`:is(${site.radio}){background:url(${await url(Y.button(48, '#efe2c4'))}) center/24px!important;border:0!important;box-shadow:none!important;width:24px!important;height:24px!important} :checked + :is(${site.radio}){background-image:url(${await url(Y.button(48, c.pop, '#fff3dc'))})!important} :is(${site.radio})::before,:is(${site.radio})::after{display:none!important}`);
    sewn(site.panels, panel, over, 52, site.out ?? 20);
    sewn(site.sides, side, blanket, 60, 14);
  });

  // Words small enough to be read stay words, but in thread.
  await timed('thread', async () => {
    const thread = async (color) => {
      const cl = new Y.Cloth(66, 66, { wrap: true }).base(Y.tint(Y.rgb(color), 0.85), -1);
      for (let k = 0; k < 66; k += 3) for (let s = 0; s < 66; s += 11) cl.strand([[s, k + s / 2 - 40, 0], [s + 5.5, k + s / 2 - 37, 1], [s + 11, k + s / 2 - 34.5, 0]], 1.4, Y.tint(Y.rgb(color), 0.94 + ((k * 7 + s) % 5) * 0.05), { fuzz: 0, plies: 1, twist: 0 });
      return tile(cl.light({ hairs: 0, relief: 0.6, shade: 0.35 }));
    };
    const ink = await thread(c.ink), link = await thread(c.link);
    const t = site.text || 'p, li, td, th, dd, dt, figcaption, label, span, div';
    css.push(`:is(${site.panels}) :is(${t}), :is(${site.sides || '#_'}) :is(${t}){color:${c.ink}!important;font-weight:500;text-shadow:0 1px 0 #fff7,0 .6px .8px #0005}
      :is(${site.panels}, ${site.sides || '#_'}) a{color:transparent!important;-webkit-text-fill-color:transparent;background:${link}!important;-webkit-background-clip:text!important;font-weight:650;text-shadow:none!important;text-decoration:underline dashed ${c.link}aa 1.5px!important;text-underline-offset:3px}
      :is(${site.panels}, ${site.sides || '#_'}) a *{color:inherit!important;text-shadow:none!important}
      :is(${site.lead || '#_'}){-webkit-text-fill-color:transparent;background:${ink}!important;-webkit-background-clip:text!important;text-shadow:none!important}`);
  });
  document.head.append(Object.assign(document.createElement('style'), { textContent: css.join('\n') }));
  await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));

  // Things drawn one by one, laid over the element they stand for.
  const laid = []; let now = '';
  const lay = async (el, cv, grow = 0) => {
    const b = el.getBoundingClientRect();
    const o = document.createElement('canvas');
    o.width = cv.width; o.height = cv.height; o.getContext('2d').drawImage(cv, 0, 0);
    o.style.cssText = `position:absolute;left:${b.left + scrollX - grow}px;top:${b.top + scrollY - grow}px;width:${cv.width / S}px;height:${cv.height / S}px;pointer-events:none;z-index:${site.z || 5}`;
    document.body.append(o);
    laid.push({ el, o, cv, x: b.left, y: b.top, kind: now });
    if (site.animate) o.style.visibility = 'hidden';
    return o;
  };
  /** The text of an element, line by line as the page broke it, as a mask. */
  const letters = (el, font, grow, scale = 1) => {
    const b = el.getBoundingClientRect(), cs = getComputedStyle(el), walk = document.createTreeWalker(el, NodeFilter.SHOW_TEXT), lines = [];
    for (let n; (n = walk.nextNode());) for (let i = 0; i < n.data.length; i++) {
      const r = document.createRange(); r.setStart(n, i); r.setEnd(n, i + 1);
      const q = r.getClientRects()[0]; if (!q || !q.width) continue;
      const l = lines[lines.length - 1];
      if (l && Math.abs(l.y - q.top) < q.height * 0.6) { l.s += n.data[i]; l.r = q.right; l.b = Math.max(l.b, q.bottom); } else lines.push({ s: n.data[i], x: q.left, y: q.top, r: q.right, b: q.bottom });
    }
    const size = parseFloat(cs.fontSize) * scale;
    const wide = Math.max(b.width, ...lines.map((l) => l.r - b.left)) + grow * 2;
    return Y.maskOf(wide * S, (b.height + grow * 2) * S, (g) => {
      g.textBaseline = 'middle';
      for (const l of lines) {
        const text = l.s.trim(); g.font = font.replace('SIZE', size * S + 'px');
        const room = (b.right - l.x + grow) * S, w = g.measureText(text).width;
        if (w > room) g.font = font.replace('SIZE', (size * S * room) / w + 'px');
        if (g.lineJoin = 'round') { g.lineWidth = site.fat ?? 0; if (g.lineWidth) g.strokeText(text, (l.x - b.left + grow) * S, ((l.y + l.b) / 2 - b.top + grow) * S); }
        g.fillText(text, (l.x - b.left + grow) * S, ((l.y + l.b) / 2 - b.top + grow) * S);
      }
    });
  };
  /** Every letter of an element worked in fine thread, in its own font and colour. */
  const stitched = (el, grow = 4) => {
    const b = el.getBoundingClientRect(), w = Math.ceil((b.width + grow * 2) * S), h = Math.ceil((b.height + grow * 2) * S), by = new Map();
    const walk = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    for (let n; (n = walk.nextNode());) {
      const p = n.parentElement, cs = getComputedStyle(p); if (/^(STYLE|SCRIPT)$/.test(p.tagName) || cs.visibility === 'hidden') continue;
      const col = p.closest('a') ? c.link : c.ink;
      for (const m of n.data.matchAll(/\S+/g)) {
        const r = document.createRange(); r.setStart(n, m.index); r.setEnd(n, m.index + m[0].length);
        const q = r.getClientRects()[0]; if (!q || !q.width) continue;
        if (!by.has(col)) by.set(col, []);
        by.get(col).push([m[0], (q.left - b.left + grow) * S, ((q.top + q.bottom) / 2 - b.top + grow) * S, `${cs.fontStyle} ${cs.fontWeight} ${parseFloat(cs.fontSize) * S}px ${cs.fontFamily}`]);
      }
    }
    const parts = []; let n = 0;
    for (const [col, words] of by) parts.push([Y.satin(Y.maskOf(w, h, (k) => { k.textBaseline = 'middle'; k.lineWidth = 0.5; for (const [t, x, y, font] of words) { k.font = font; k.fillText(t, x, y + 1); k.strokeText(t, x, y + 1); } }), col, { thread: 0.82, lift: 1, angle: -0.62, inset: 0.45, drop: 0.32 }), 0, 0, n / by.size, ++n / by.size]);
    return Y.assemble(w, h, parts);
  };
  const hide = (el, keep = false) => { if (el.matches('a')) el.style.setProperty('background', 'none', 'important'); el.style.setProperty('color', 'transparent', 'important'); el.style.setProperty('text-shadow', 'none', 'important'); for (const k of el.querySelectorAll('*')) { k.style.setProperty('color', 'transparent', 'important'); if (!keep) k.style.setProperty('background', 'none', 'important'); else if (k.closest('a')) k.style.setProperty('background', 'none', 'important'); k.style.setProperty('text-shadow', 'none', 'important'); if (!keep) k.style.setProperty('text-decoration', 'none', 'important'); } };

  // One at a time, as it comes near the screen, so the page stays usable.
  const queue = [], wait = new Map();
  let busy = false;
  const work = async () => {
    if (busy) return; busy = true;
    while (queue.length) {
      queue.sort((a, b) => Math.abs(a.getBoundingClientRect().top - innerHeight / 3) - Math.abs(b.getBoundingClientRect().top - innerHeight / 3));
      const el = queue.shift(), [kind, f] = wait.get(el); wait.delete(el); now = kind;
      try { await timed(kind, () => f(el)); } catch (e) { console.log('picture or text kept: ' + e.message); }
      await new Promise((r) => setTimeout(r));
    }
    busy = false;
  };
  const near = new IntersectionObserver((es) => { for (const e of es) if (e.isIntersecting && wait.has(e.target)) { near.unobserve(e.target); queue.push(e.target); } work(); }, { rootMargin: '500px' });
  const when = (kind, els, f) => { for (const el of els) if (!wait.has(el)) { wait.set(el, [kind, f]); near.observe(el); } };
  const script = '400 SIZE "SignPainter-HouseScript", "SignPainter"', round = '700 SIZE "Arial Rounded MT Bold"';

  when('big letters', all(site.title), async (el) => { const m = letters(el, script, 26, site.titleScale || 1.5); hide(el); await lay(el, Y.chenille(m, c.pile2 || c.pop, { yarn: site.yarn || 2.9, puff: 0.8 }), 26); });
  let turn = 0;
  when('cord headings', all(site.cords), async (el) => {
    const m = letters(el, script, 14, site.cordScale || 1.2), col = [c.link, c.pop, c.ground][turn++ % 3];
    hide(el); await lay(el, Y.lines(Y.centreLines(m), m.w, m.h, col, turn % 2 ? { r: 4.2 } : { kind: 'chain', r: 4.4 }), 14);
  });
  when('headings', all(site.headings), async (el) => { const m = letters(el, round, 8, 1.1); hide(el); await lay(el, Y.satin(m, [c.pop, c.ground, c.link][turn % 3], { thread: 1.25, lift: 0.9, inset: 0.7, drop: 0.45 }), 8); });
  when('body text', all(site.stitch).filter((e) => { const b = e.getBoundingClientRect(); return b.height > 30 || b.width > e.textContent.trim().length * 4.5; }).filter((e) => getComputedStyle(e).fontSize !== '0px' && e.scrollWidth <= e.clientWidth + 4 || getComputedStyle(e).display === 'inline'), async (el) => { const cv = stitched(el); hide(el, true); await lay(el, cv, 4); });
  when('buttons', all(site.buttons), async (el) => {
    const b = el.getBoundingClientRect(), g = 7, p = Y.patch((b.width + g * 2) * S, (b.height + g * 2) * S, c.pop, c.trim, { radius: 16, thick: 5 }), m = letters(el, round, g, 1);
    const cv = Y.assemble(p.width, p.height, [[p, 0, 0, 0, 0.45], [Y.satin(m, '#fff3dc', { thread: 0.95, inset: 0.75, lift: 1, drop: 0.3 }), 0, 0, 0.5, 1]]);
    hide(el); await lay(el, cv, g);
  });
  when('pictures', all(site.pictures), async (el) => {
    const b = el.getBoundingClientRect(); if (b.width < 40 || b.height < 40) return;
    const im = new Image(); im.crossOrigin = 'anonymous'; im.src = el.poster || el.currentSrc || el.src;
    await im.decode();
    const g = 9, w = Math.round(b.width * S), h = Math.round(b.height * S);
    const art = site.knitted && el.closest(site.knitted) ? Y.intarsia(im, w, h, { sw: 10, sh: 8, colors: 20 }) : Y.embroider(im, w, h);
    const rim = Y.patch(w + g * 2 * S, h + g * 2 * S, '#000000', c.trim, { hollow: true, thick: 8, radius: 16 });
    const cv = Y.assemble(rim.width, rim.height, [[art, g * S, g * S, 0.12, 1], [rim, 0, 0, 0, 0.12]]);
    el.style.opacity = 0;
    await lay(el, cv, g);
  });
  // Done, for now, when nothing near the screen is still waiting.
  await new Promise((r) => setTimeout(r, 300));
  while (busy || queue.length) await new Promise((r) => setTimeout(r, 50));
  if (site.animate) globalThis.film = globalThis.stopMotion({ laid, site, c, S });
  took.all = Math.round(performance.now() - t0);
  return took;
};
