// Plays the making of a page back as stop motion: twelve poses a second, no
// tweening, and hands that are never quite steady. Every stitch appears in the
// order yarn.js really laid it.
globalThis.stopMotion = ({ laid, site, c, S }) => {
  const FPS = 12, shake = (n, k) => Math.sin(n * 12.9898 + k * 78.233) * 0.5;
  const top = document.createElement('div');
  top.style.cssText = 'position:fixed;inset:0;z-index:2147483000;pointer-events:none;overflow:hidden';
  const old = document.createElement('div');
  old.style.cssText = `position:absolute;inset:0;background:${site.old ? `url(${site.old}) 0 0/100% auto` : '#b98f63'}`;
  top.append(old); document.body.append(top);
  const style = document.createElement('style');
  style.textContent = '[data-made]::after{-webkit-mask:conic-gradient(from -45deg,#000 var(--made,360deg),transparent 0)}';
  document.head.append(style);

  // Tools: a wooden knitting needle with live loops on it, and sewing needles.
  const Y = globalThis.Yarn;
  const rod = (() => {
    const w = innerWidth * S + 240, h = 74, cl = new Y.Cloth(w, h);
    for (let x = 20; x < w; x += 46) cl.strand(Y.curve([[x - 13, -4, 0], [x - 7, 24, 8], [x + 3, 53, 10], [x + 10, 55, 9]], 3), 6.6, c.ground, { fuzz: 0.4 });
    const yarn = cl.light({ drop: 0.7 }), cv = document.createElement('canvas');
    cv.width = w; cv.height = h; cv.style.cssText = `position:absolute;left:-60px;width:${w / S}px;height:${h / S}px`;
    const g = cv.getContext('2d'), wood = g.createLinearGradient(0, 18, 0, 46);
    wood.addColorStop(0, '#e9c48e'); wood.addColorStop(0.35, '#d2a164'); wood.addColorStop(1, '#7c5028');
    g.shadowColor = '#0009'; g.shadowBlur = 10; g.shadowOffsetY = 9; g.fillStyle = wood; g.beginPath(); g.roundRect(20, 18, w - 90, 27, 13); g.fill();
    g.shadowColor = 'transparent'; g.globalAlpha = 0.12; g.fillStyle = '#4b2c10';
    for (let i = 0; i < 160; i++) g.fillRect(30 + ((i * 7919) % (w - 160)), 22 + ((i * 31) % 20), 40 + ((i * 53) % 120), 1);
    g.globalAlpha = 1;
    // Each loop passes over the needle in front.
    g.drawImage(yarn, 0, 0);
    return cv;
  })();
  top.append(rod);
  const tools = document.createElement('canvas');
  tools.width = innerWidth * S; tools.height = innerHeight * S; tools.style.cssText = 'position:absolute;inset:0;width:100%;height:100%';
  top.append(tools);
  const t2 = tools.getContext('2d');
  const needle = (x, y, color, n) => {
    const a = -0.95 + shake(n, x) * 0.35, L = 165, ex = x + Math.cos(a) * L, ey = y + Math.sin(a) * L;
    t2.lineCap = 'round';
    t2.strokeStyle = '#0005'; t2.lineWidth = 6; t2.beginPath(); t2.moveTo(x + 9, y + 12); t2.lineTo(ex + 16, ey + 24); t2.stroke();
    t2.strokeStyle = color; t2.lineWidth = 5; t2.beginPath(); t2.moveTo(ex - 5, ey + 7); t2.bezierCurveTo(ex + 90, ey - 30, ex + 40 + shake(n, 3) * 60, ey + 150, x - 6, y + 4); t2.stroke();
    const steel = t2.createLinearGradient(x, y, x + 7, y + 5); steel.addColorStop(0, '#fdfdfd'); steel.addColorStop(0.5, '#b9c0c6'); steel.addColorStop(1, '#6f7880');
    t2.fillStyle = steel; const px = -Math.sin(a), py = Math.cos(a);
    t2.beginPath(); t2.moveTo(x, y); t2.lineTo(ex + px * 6, ey + py * 6); t2.arc(ex, ey, 6, a + Math.PI / 2, a - Math.PI / 2, true); t2.closePath(); t2.fill();
    t2.strokeStyle = '#4a5157'; t2.lineWidth = 2; t2.beginPath(); t2.moveTo(ex - Math.cos(a) * 14, ey - Math.sin(a) * 14); t2.lineTo(ex, ey); t2.stroke();
  };

  // ---- the running order, in frames ----
  const HOLD = 7, KNIT = 30;
  const pieces = [...document.querySelectorAll(site.panels || '#_'), ...document.querySelectorAll(site.sides || '#_')].filter((e) => e.getClientRects().length).map((el, i) => ({ el, at: HOLD + KNIT - 6 + i * 4 }));
  const ready = HOLD + KNIT + 2, tall = innerHeight;
  const long = { 'big letters': 30, pictures: 54, 'cord headings': 18, headings: 14, 'body text': 9, buttons: 14 };
  const seen = laid.filter((j) => j.y < innerHeight && j.y + j.cv.height / S > 0);
  const jobs = seen.map((j) => ({ ...j, at: Math.round(ready + (j.kind === 'big letters' ? 0 : 4 + (Math.max(0, j.y) / tall) * 46) + (j.kind === 'pictures' ? -8 : 0)), long: long[j.kind] || 12 }));
  for (const j of jobs) {
    const g = j.cv.getContext('2d'); j.full = g.getImageData(0, 0, j.cv.width, j.cv.height); j.part = new ImageData(j.cv.width, j.cv.height); j.g = j.o.getContext('2d');
    // Where the needle is at each moment: the thread laid last.
    if (/letters|cord|pictures/.test(j.kind)) { j.spots = new Int32Array(101); const best = new Float32Array(101).fill(-1); for (let i = 0; i < j.cv.order.length; i += 3) { const t = j.cv.order[i], k = Math.floor(t * 100); if (t > best[k] && j.full.data[i * 4 + 3] > 200) { best[k] = t; j.spots[k] = i; } } }
  }
  const text = [...document.querySelectorAll(site.lead || '#_')].filter((p) => { const b = p.getBoundingClientRect(); return b.height > 8 && b.top < tall && b.bottom > 0; }).map((el) => {
    const b = el.getBoundingClientRect(), lh = parseFloat(getComputedStyle(el).lineHeight) || 24;
    return { el, lh, lines: Math.max(1, Math.round(b.height / lh)), at: Math.round(ready + 8 + (b.top / tall) * 42) };
  });
  const frames = Math.max(ready, ...jobs.map((j) => j.at + j.long), ...text.map((t) => t.at + t.lines * 2)) + 6;

  const drop = [[0, -46, -2.2, 1.07], [0, -16, 1.1, 1.03], [1, 3, -0.5, 1.004], [0, 0, 0, 1]];
  function frame(n) {
    t2.clearRect(0, 0, tools.width, tools.height);
    // 1. The cloth is knitted down over the old page, a few rows a frame.
    const k = Math.min(1, Math.max(0, (n - HOLD) / KNIT)), rowPx = 11.5, y = Math.round((k * (tall + 50)) / rowPx) * rowPx;
    old.style.clipPath = `inset(${Math.min(tall, y)}px 0 0 0)`; old.style.visibility = k < 1 ? '' : 'hidden';
    rod.style.visibility = k > 0 && k < 1 ? '' : 'hidden';
    rod.style.transform = `translate(${(n % 2 ? 9 : -7) + shake(n, 1) * 6}px,${y - 13}px) rotate(${shake(n, 2) * 0.5}deg)`;
    // 2. Pieces of sweatshirt are laid on, then stitched round the edge.
    for (const p of pieces) {
      const d = n - p.at, s = p.el.style; p.el.dataset.made = '';
      s.setProperty('visibility', d < 0 ? 'hidden' : '', d < 0 ? 'important' : '');
      const q = drop[Math.min(3, Math.max(0, d))];
      s.transform = d < 3 ? `translate(${q[0]}px,${q[1]}px) rotate(${q[2]}deg) scale(${q[3]})` : '';
      s.setProperty('--made', Math.min(360, Math.max(0, ((d - 3) / 22) * 360)) + 'deg');
    }
    // 3. Everything on them is worked in thread.
    for (const j of jobs) {
      const p = (n - j.at) / j.long;
      j.o.style.visibility = p < 0 ? 'hidden' : '';
      j.el.style.visibility = p < 0 ? 'hidden' : '';
      if (p < 0) continue;
      if (j.kind === 'buttons') { const d = n - j.at, q = drop[Math.min(3, d)]; j.o.style.transform = d < 3 ? `translate(${q[0]}px,${q[1] * 0.5}px) rotate(${q[2] * 2}deg) scale(${q[3]})` : ''; }
      if (j.done && p >= 1) continue;
      const a = j.full.data, b = j.part.data, o = j.cv.order, A = new Uint32Array(a.buffer), B = new Uint32Array(b.buffer);
      if (p >= 1) { j.g.putImageData(j.full, 0, 0); j.done = true; continue; }
      j.done = false;
      for (let i = 0; i < o.length; i++) B[i] = o[i] <= p ? A[i] : 0;
      j.g.putImageData(j.part, 0, 0);
      if (j.spots && site.tools !== false) { const i = j.spots[Math.floor(p * 100)] || 0, w = j.cv.width, r = j.o.getBoundingClientRect(); if (i) needle(r.left * S + (i % w), r.top * S + Math.floor(i / w), { 'big letters': c.pop, pictures: '#e8dcc6' }[j.kind] || c.link, n); }
    }
    // 4. Long text goes in line by line, left to right.
    for (const t of text) {
      const d = (n - t.at) / 2, s = t.el.style;
      if (d >= t.lines) { s.webkitMask = ''; s.visibility = ''; continue; }
      s.visibility = d < 0 ? 'hidden' : '';
      const l = Math.max(0, Math.floor(d));
      s.webkitMask = `linear-gradient(#000 0 0) 0 0/100% ${l * t.lh}px no-repeat, linear-gradient(#000 0 0) 0 ${l * t.lh}px/${(d - l) * 100 + 25}% ${t.lh}px no-repeat`;
    }
    if (n >= frames) { top.style.display = 'none'; for (const p of pieces) { p.el.style.transform = ''; delete p.el.dataset.made; } } else top.style.display = '';
  }
  for (const j of laid) if (!seen.includes(j)) j.o.style.visibility = '';
  frame(0);
  return { frames, frame, fps: FPS, play: () => new Promise((r) => { let n = 0; const id = setInterval(() => { frame(++n); if (n >= frames) { clearInterval(id); r(); } }, 1000 / FPS); }) };
};
