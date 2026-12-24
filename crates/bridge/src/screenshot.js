// Runs in Morph's isolated world. Without `png`: where on screen the things an
// agent mustn't see are. With it: the picture with those painted over, scaled
// down, as JPEG. The page itself is never touched.
async (png, rects, maxWidth) => {
  if (!png) {
    // Keep in step with `is_secret` in browser.rs. Names count too: "show
    // password" turns the field into ordinary text.
    const secret = (el) => el.matches('input, textarea') && (el.type === 'password'
      || (el.getAttribute('autocomplete') ?? '').toLowerCase().split(/\s+/).some((t) => t.startsWith('cc-') || t === 'one-time-code' || t.endsWith('-password'))
      || ['name', 'id'].some((a) => /passw|passcode|passphrase|pwd|cvv|cvc|card-?_?num|ccnum|one-?_?time/i.test(el.getAttribute(a) ?? '')));
    // Would something draw it a second time, outside its own box?
    const twice = (el) => {
      for (let n = el; n; n = n.assignedSlot ?? n.parentElement ?? (n.getRootNode() instanceof ShadowRoot ? n.getRootNode().host : null)) {
        const s = getComputedStyle(n);
        if (/drop-shadow|url\(/.test(s.filter) || (s.webkitBoxReflect && s.webkitBoxReflect !== 'none')) return true;
      }
      return false;
    };
    let copied = false;
    const out = [];
    const walk = (root) => {
      for (const el of root.querySelectorAll('*')) {
        // Frames are other documents: payment forms use them, and we can't tell.
        const kind = secret(el) ? 'secret' : /^(iframe|frame|object|embed|fencedframe)$/.test(el.localName) ? 'frame' : null;
        if (kind) {
          copied ||= twice(el);
          const r = el.getBoundingClientRect();
          if (r.width && r.height && r.right > 0 && r.bottom > 0 && r.left < innerWidth && r.top < innerHeight) out.push({ kind, x: r.x, y: r.y, w: r.width, h: r.height });
        }
        if (el.shadowRoot) walk(el.shadowRoot);
      }
    };
    walk(document);
    const why = copied ? 'a shadow or reflection draws a secret field or frame a second time, so it can\'t be painted over. Remove that styling (filter: drop-shadow, -webkit-box-reflect) or the remix'
      : visualViewport.scale !== 1 ? 'the window is pinch-zoomed; ask the person to zoom back out'
      : document.activeViewTransition ? 'the page is in the middle of a transition; try again' : null;
    return { rects: out, width: innerWidth, why };
  }
  const bytes = Uint8Array.from(atob(png), (c) => c.charCodeAt(0));
  const image = await createImageBitmap(new Blob([bytes], { type: 'image/png' }));
  const scale = Math.min(1, maxWidth / image.width);
  const canvas = new OffscreenCanvas(Math.round(image.width * scale), Math.round(image.height * scale));
  const c = canvas.getContext('2d');
  c.drawImage(image, 0, 0, canvas.width, canvas.height);
  const css = canvas.width / innerWidth;
  c.fillStyle = '#7f7f7f';
  for (const r of rects) c.fillRect(Math.floor(r.x * css) - 1, Math.floor(r.y * css) - 1, Math.ceil(r.w * css) + 2, Math.ceil(r.h * css) + 2);
  const blob = await canvas.convertToBlob({ type: 'image/jpeg', quality: 0.8 });
  const data = new Uint8Array(await blob.arrayBuffer());
  let s = '';
  for (let i = 0; i < data.length; i += 0x8000) s += String.fromCharCode(...data.subarray(i, i + 0x8000));
  return { jpeg: btoa(s), width: canvas.width, height: canvas.height };
}
