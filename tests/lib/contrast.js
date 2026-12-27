// How well can the text on screen be read? Measured from pixels: the page is
// photographed with its letters see-through, and each piece of text's colour
// is compared with what's really drawn behind it. Computed styles can't tell,
// since wool, photos and gradients are pictures. Headings a theme draws over
// their own see-through letters are measured by photographing the page with and
// without the drawing: what differs is the letters.

/** Every piece of text on screen as { id, text, big, worst, typical, enough }.
 * `worst` is the contrast against the 5% of pixels behind it that are worst for
 * it. An `id` stays the same while the page keeps its text nodes and fields. */
export async function contrast(page) {
  const list = await page.evaluate(() => {
    const ids = (window.__contrastIds ??= { map: new WeakMap(), n: 0 });
    const k = new OffscreenCanvas(1, 1).getContext('2d', { willReadFrequently: true });
    const rgba = (c) => { k.clearRect(0, 0, 1, 1); k.fillStyle = c; k.fillRect(0, 0, 1, 1); return [...k.getImageData(0, 0, 1, 1).data]; };
    const up = (n) => n.assignedSlot ?? n.parentElement ?? (n.getRootNode() instanceof ShadowRoot ? n.getRootNode().host : null);
    const holds = (a, b) => { for (let n = b; n; n = up(n)) if (n === a) return true; return false; };
    const hit = (x, y) => { let e = document.elementFromPoint(x, y); for (let i; e?.shadowRoot && (i = e.shadowRoot.elementFromPoint(x, y)) && i !== e;) e = i; return e; };
    const out = [];
    // The ring around what has the focus covers a little of what's beside it.
    const focused = document.activeElement !== document.body && document.activeElement, f = focused && focused.getBoundingClientRect();
    const ringed = (el, x, y, w, h) => f && x < f.right + 8 && x + w > f.left - 8 && y < f.bottom + 8 && y + h > f.top - 8 && !holds(focused, el);
    const add = (key, el, text, rects, color, style, drawn) => {
      // Small boxes along the text, without those that something else covers.
      const cells = [];
      // What its containers cut off isn't there, like words meant only for screen readers.
      let [x0, y0, x1, y1] = [0, 0, innerWidth, innerHeight];
      for (let p = el; p; p = up(p)) {
        const s = getComputedStyle(p);
        if (s.clip !== 'auto' || s.clipPath !== 'none' || (s.overflow !== 'visible' && s.display !== 'inline')) { const b = p.getBoundingClientRect(); [x0, y0, x1, y1] = [Math.max(x0, b.left), Math.max(y0, b.top), Math.min(x1, b.right), Math.min(y1, b.bottom)]; }
      }
      for (const r of rects) {
        if (r.width < 4 || r.height < 6) continue;
        const n = Math.min(40, Math.max(1, Math.floor(r.width / 8))), w = r.width / n;
        for (let i = 0; i < n; i++) {
          const x = r.x + i * w, y = r.y + r.height * 0.2, h = r.height * 0.6;
          if (x < x0 || y < y0 || x + w > x1 || y + h > y1 || ringed(el, x, y, w, h)) continue;
          if ([[x + 0.5, y + 0.5], [x + w - 0.5, y + h - 0.5]].every(([a, b]) => { const e = hit(a, b); return e && (holds(el, e) || holds(e, el)); })) cells.push([x, y, w, h].map(Math.floor));
        }
      }
      if (!cells.length) return;
      let opacity = 1;
      for (let p = el; p; p = up(p)) opacity *= +getComputedStyle(p).opacity;
      const c = rgba(color), size = parseFloat(style.fontSize);
      if (!ids.map.has(key)) ids.map.set(key, ids.n++);
      out.push({ id: ids.map.get(key), text: text.trim().replace(/\s+/g, ' ').slice(0, 50), color: c.slice(0, 3), alpha: c[3] / 255 * opacity, big: size >= 24 || (size >= 18.66 && +style.fontWeight >= 700), cells, drawn: !!drawn });
    };
    const read = (root) => {
      const w = document.createTreeWalker(root, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT);
      for (let n; (n = w.nextNode());) {
        if (n.nodeType === 1) {
          if (n.shadowRoot) read(n.shadowRoot);
          if (!n.matches('input:not([type=checkbox], [type=radio], [type=range], [type=color], [type=file], [type=image], [type=hidden]), textarea') || !n.checkVisibility({ visibilityProperty: true, opacityProperty: true })) continue;
          const s = getComputedStyle(n), hint = !n.value && n.placeholder;
          if (!n.value && !hint) continue;
          const b = n.getBoundingClientRect(), [l, t, r, e] = ['Left', 'Top', 'Right', 'Bottom'].map((d) => parseFloat(s[`padding${d}`]) + parseFloat(s[`border${d}Width`]));
          const p = hint ? getComputedStyle(n, '::placeholder') : s;
          add(n, n, n.type === 'password' ? 'a password' : n.value || hint, [new DOMRect(b.x + l, b.y + t, Math.min(60, b.width - l - r), Math.min(parseFloat(s.fontSize) * 1.3, b.height - t - e))], p.webkitTextFillColor, p);
          continue;
        }
        const el = n.parentElement ?? n.getRootNode().host;
        if (!n.data.trim() || !el || el.closest('script, style, noscript, option, textarea, title') || !el.checkVisibility({ visibilityProperty: true, opacityProperty: true })) continue;
        // Emoji draw their own colours.
        const part = /[^\s\p{Extended_Pictographic}\u200d\ufe0f](?:[^\p{Extended_Pictographic}]*[^\s\p{Extended_Pictographic}])?/u.exec(n.data);
        if (!part) continue;
        const g = document.createRange(), s = getComputedStyle(el);
        g.setStart(n, part.index); g.setEnd(n, part.index + part[0].length);
        if (s.webkitBackgroundClip === 'text') continue; // the text is a picture
        let drawn_ = false;
        const drawn = s.webkitTextFillColor === 'rgba(0, 0, 0, 0)' && el.closest('h1, h2, h3, h4, [role="heading" i]');
        if (drawn && getComputedStyle(drawn).borderImageSource.startsWith('url(')) drawn_ = true;
        add(n, el, n.data, [...g.getClientRects()].slice(0, 6), s.webkitTextFillColor, s, drawn_);
      }
    };
    read(document);
    return out;
  });
  const sheet = await page.evaluateHandle(() => {
    const roots = [document], find = (r) => { for (const e of r.querySelectorAll('*')) if (e.shadowRoot) { roots.push(e.shadowRoot); find(e.shadowRoot); } };
    find(document);
    const s = new CSSStyleSheet();
    // First of the layers, so its !important wins over a theme's.
    const bare = new CSSStyleSheet();
    bare.replaceSync('@layer morph-contrast { :is(h1, h2, h3, h4, [role="heading" i]) { border-image-source: none !important } }');
    s.replaceSync('@layer morph-contrast { *, *::placeholder, *::before, *::after { -webkit-text-fill-color: transparent !important; text-shadow: none !important; text-decoration-color: transparent !important; caret-color: transparent !important; transition-duration: 0s !important; transition-delay: 0s !important } }');
    for (const r of roots) r.adoptedStyleSheets = [s, ...r.adoptedStyleSheets];
    return { s, bare, roots };
  });
  // Straight from CDP: Playwright's own screenshot edits the page.
  const cdp = await page.context().newCDPSession(page);
  let png, plain;
  try {
    await page.evaluate(() => new Promise((r) => { requestAnimationFrame(() => requestAnimationFrame(r)); setTimeout(r, 500); }));
    png = (await cdp.send('Page.captureScreenshot', { format: 'png' })).data;
    if (list.some((t) => t.drawn)) {
      await page.evaluate(({ bare, roots }) => { for (const r of roots) r.adoptedStyleSheets = [bare, ...r.adoptedStyleSheets]; return new Promise((r) => { requestAnimationFrame(() => requestAnimationFrame(r)); setTimeout(r, 500); }); }, sheet);
      plain = (await cdp.send('Page.captureScreenshot', { format: 'png' })).data;
    }
  } finally {
    await page.evaluate(({ s, bare, roots }) => { for (const r of roots) r.adoptedStyleSheets = [...r.adoptedStyleSheets].filter((x) => x !== s && x !== bare); }, sheet);
    await cdp.detach();
  }
  return page.evaluate(async ({ list, png, plain }) => {
    const read = async (data) => {
      const img = await createImageBitmap(new Blob([Uint8Array.from(atob(data), (c) => c.charCodeAt(0))]));
      const g = new OffscreenCanvas(img.width, img.height).getContext('2d', { willReadFrequently: true });
      g.drawImage(img, 0, 0);
      return g;
    };
    const x = await read(png), under_ = plain && await read(plain), scale = x.canvas.width / innerWidth;
    const lin = (v) => { v /= 255; return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }, lum = (c) => 0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2]);
    return list.map(({ id, text, color, alpha, big, cells, drawn }) => {
      const rs = [];
      if (drawn) {
        // Of the pixels the drawing changes, the half that differs most is thread; the rest is its shadow.
        for (const cell of cells) {
          const at = cell.map((v) => Math.max(1, Math.round(v * scale))), a = x.getImageData(...at).data, b = under_.getImageData(...at).data;
          for (let i = 0; i < a.length; i += 4) {
            const p = [a[i], a[i + 1], a[i + 2]], q = [b[i], b[i + 1], b[i + 2]];
            if (Math.abs(p[0] - q[0]) + Math.abs(p[1] - q[1]) + Math.abs(p[2] - q[2]) < 60) continue;
            const [m, n] = [lum(p), lum(q)];
            rs.push((Math.max(m, n) + 0.05) / (Math.min(m, n) + 0.05));
          }
        }
        rs.sort((a, b) => a - b);
        const typical = +(rs[rs.length >> 1] ?? 1).toFixed(2);
        return { id, text, big, color: 'drawn', worst: typical, typical, enough: typical >= 3 };
      }
      for (const cell of cells) {
        const d = x.getImageData(...cell.map((v) => Math.max(1, Math.round(v * scale)))).data;
        for (let i = 0; i < d.length; i += 4) {
          const under = [d[i], d[i + 1], d[i + 2]], a = lum(color.map((v, j) => v * alpha + under[j] * (1 - alpha))), b = lum(under);
          rs.push((Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05));
        }
      }
      rs.sort((a, b) => a - b);
      const worst = +rs[Math.floor(rs.length * 0.05)].toFixed(2);
      return { id, text, big, color: color.join(' '), worst, typical: +rs[rs.length >> 1].toFixed(2), enough: worst >= (big ? 3 : 4.5) };
    });
  }, { list, png, plain });
}

/** The pieces of text that could be read before and can't be now. */
export const lost = (before, after) => {
  const was = new Map(before.map((t) => [t.id, t]));
  return after.filter((t) => !t.enough && was.get(t.id)?.enough).map((t) => ({ ...t, before: was.get(t.id).worst }));
};
