// Runs in Morph's isolated world. `step`:
//   measure  what the fields and frames in `els` are; Rust decides which count
//   cover    make `els` invisible, and wait until that's on screen
//   check    are they all still invisible, with no transition playing?
//   uncover  put everything back
//   shrink   scale the picture down, as JPEG
// Secrets are taken off the page for the moment of the picture, not painted
// over in it: a copy, a reflection or a moving field would escape the paint.
async ({ step, png, maxWidth }, ...els) => {
  const MARK = 'data-morph-cover';
  const state = (globalThis.__morphCover ??= { on: [], roots: new Set(), timer: 0 });
  const uncover = () => {
    clearTimeout(state.timer);
    for (const el of state.on) el.removeAttribute(MARK);
    for (const root of state.roots) root.adoptedStyleSheets = [...root.adoptedStyleSheets].filter((s) => s !== state.sheet);
    state.on = []; state.roots.clear();
  };
  const covered = () => state.on.every((el) => !el.isConnected || getComputedStyle(el).opacity === '0');

  if (step === 'measure') {
    return els.map((el) => {
      const r = el.getBoundingClientRect();
      const a = (n) => el.getAttribute(n) ?? '';
      return { field: el.matches('input, textarea'), type: el.type ?? '', autocomplete: a('autocomplete'), names: [a('name'), a('id')],
        shown: r.width > 0 && r.height > 0 && r.right > 0 && r.bottom > 0 && r.left < innerWidth && r.top < innerHeight };
    });
  }
  if (step === 'cover') {
    uncover();
    // Opacity, not visibility: a field someone is typing in keeps its focus.
    // !important in a layer beats the site's and the lens's ordinary rules;
    // `covered` catches anything that still wins.
    if (!state.sheet) {
      state.sheet = new CSSStyleSheet();
      state.sheet.replaceSync(`@layer morph-cover { [${MARK}] { opacity: 0 !important; transition: none !important } }`);
    }
    for (const el of els) {
      const root = el.getRootNode(); // the document, or a web component's root, closed ones too
      if (!state.roots.has(root)) { root.adoptedStyleSheets = [...root.adoptedStyleSheets, state.sheet]; state.roots.add(root); }
      el.setAttribute(MARK, '');
      state.on.push(el);
    }
    // If Morph's bridge dies halfway, the page mustn't stay like this.
    state.timer = setTimeout(uncover, 5000);
    const drawn = new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    await Promise.race([drawn, new Promise((r) => setTimeout(r, 250))]); // a window in the background may not draw
    return covered();
  }
  if (step === 'check') return covered() && state.on.length === els.length && els.every((el) => state.on.includes(el)) && !document.activeViewTransition;
  if (step === 'uncover') return uncover();

  const bytes = Uint8Array.from(atob(png), (c) => c.charCodeAt(0));
  const image = await createImageBitmap(new Blob([bytes], { type: 'image/png' }));
  const scale = Math.min(1, maxWidth / image.width);
  const canvas = new OffscreenCanvas(Math.round(image.width * scale), Math.round(image.height * scale));
  canvas.getContext('2d').drawImage(image, 0, 0, canvas.width, canvas.height);
  const blob = await canvas.convertToBlob({ type: 'image/jpeg', quality: 0.8 });
  const data = new Uint8Array(await blob.arrayBuffer());
  let s = '';
  for (let i = 0; i < data.length; i += 0x8000) s += String.fromCharCode(...data.subarray(i, i + 0x8000));
  return { jpeg: btoa(s), width: canvas.width, height: canvas.height };
}
