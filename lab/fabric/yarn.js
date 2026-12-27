// Draws things made of yarn. Everything is strands laid into a height map
// (`Cloth`), lit from the top left, then roughened with loose fibres.
// Lab code: plain script, no dependencies, sets `globalThis.Yarn`.
(() => {
  // ---------- small helpers ----------
  let seed = 7;
  const rnd = () => { seed = (seed + 0x6d2b79f5) | 0; let t = Math.imul(seed ^ (seed >>> 15), 1 | seed); t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t; return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
  const reseed = (n) => { seed = n >>> 0; };
  const rr = (a, b) => a + (b - a) * rnd();
  const clamp = (x, a = 0, b = 1) => (x < a ? a : x > b ? b : x);
  const hash = (a, b) => { let h = (a * 374761393 + b * 668265263) | 0; h = Math.imul(h ^ (h >>> 13), 1274126177); return ((h ^ (h >>> 16)) >>> 0) / 4294967296; };
  const smooth = (t) => t * t * (3 - 2 * t);
  const noise = (x, y) => {
    const i = Math.floor(x), j = Math.floor(y), u = smooth(x - i), v = smooth(y - j);
    return (hash(i, j) * (1 - u) + hash(i + 1, j) * u) * (1 - v) + (hash(i, j + 1) * (1 - u) + hash(i + 1, j + 1) * u) * v;
  };
  const rgb = (c) => (Array.isArray(c) ? c : [parseInt(c.slice(1, 3), 16), parseInt(c.slice(3, 5), 16), parseInt(c.slice(5, 7), 16)]);
  const tint = (c, k) => c.map((v) => clamp(v * k, 0, 255));
  const mix = (a, b, t) => a.map((v, i) => v + (b[i] - v) * t);

  /** Points along a smooth curve through `pts` ([x, y, z]), about `step` apart. */
  function curve(pts, step = 2) {
    const out = [];
    for (let i = 0; i < pts.length - 1; i++) {
      const p0 = pts[i - 1] || pts[i], p1 = pts[i], p2 = pts[i + 1], p3 = pts[i + 2] || p2;
      const n = Math.max(1, Math.ceil(Math.hypot(p2[0] - p1[0], p2[1] - p1[1]) / step));
      for (let k = 0; k < n; k++) {
        const t = k / n, q = [];
        for (let a = 0; a < 3; a++) {
          const A = p0[a] || 0, B = p1[a] || 0, C = p2[a] || 0, D = p3[a] || 0;
          q.push(0.5 * (2 * B + (C - A) * t + (2 * A - 5 * B + 4 * C - D) * t * t + (3 * B - A - 3 * C + D) * t * t * t));
        }
        out.push(q);
      }
    }
    const l = pts[pts.length - 1];
    out.push([l[0], l[1], l[2] || 0]);
    return out;
  }

  // ---------- the cloth ----------
  class Cloth {
    constructor(w, h, { wrap = false } = {}) {
      this.w = w = Math.round(w); this.h = h = Math.round(h); this.wrap = wrap;
      this.H = new Float32Array(w * h).fill(-1e3);
      this.C = new Float32Array(w * h * 3);
      this.hairs = [];
      this.T = new Float32Array(w * h).fill(-1); this.now = 0;
    }

    /** Fill with a flat ground at height z. */
    base(color, z = 0, grain = 0) {
      const c = rgb(color);
      for (let i = 0; i < this.w * this.h; i++) {
        this.H[i] = z;
        const k = 1 + (rnd() - 0.5) * grain;
        this.C[i * 3] = c[0] * k; this.C[i * 3 + 1] = c[1] * k; this.C[i * 3 + 2] = c[2] * k;
      }
      return this;
    }

    /** Lay one strand. `r` may be a function of 0..1 along it. */
    strand(pts, r, color, { plies = 3, twist = 0.9, fuzz = 0.25, flat = 1, grain = 0.2, hair = 1, clip = null } = {}) {
      const c = rgb(color), { w, h, H, C, T, wrap } = this;
      let total = 0;
      for (let i = 1; i < pts.length; i++) total += Math.hypot(pts[i][0] - pts[i - 1][0], pts[i][1] - pts[i - 1][1]);
      let s0 = rnd() * 50;
      const start = s0, id = (rnd() * 1e6) | 0;
      const rad = typeof r === 'function' ? r : () => r;
      for (let i = 1; i < pts.length; i++) {
        const [ax, ay, az = 0] = pts[i - 1], [bx, by, bz = 0] = pts[i];
        const dx = bx - ax, dy = by - ay, len = Math.hypot(dx, dy) || 1e-6;
        const R = rad(clamp((s0 - start) / (total || 1)));
        const x0 = Math.floor(Math.min(ax, bx) - R), x1 = Math.ceil(Math.max(ax, bx) + R);
        const y0 = Math.floor(Math.min(ay, by) - R), y1 = Math.ceil(Math.max(ay, by) + R);
        for (let y = y0; y <= y1; y++) {
          let yy = y;
          if (wrap) yy = ((y % h) + h) % h; else if (y < 0 || y >= h) continue;
          for (let x = x0; x <= x1; x++) {
            let xx = x;
            if (wrap) xx = ((x % w) + w) % w; else if (x < 0 || x >= w) continue;
            const t = clamp(((x - ax) * dx + (y - ay) * dy) / (len * len));
            const ex = x - (ax + dx * t), ey = y - (ay + dy * t);
            const d = Math.hypot(ex, ey);
            if (d >= R) continue;
            const at = yy * w + xx;
            if (clip && !clip[at]) continue;
            const v = ((ex * -dy + ey * dx) / len >= 0 ? d : -d) / R;
            const s = s0 + t * len;
            const th = Math.asin(clamp(v, -1, 1));
            const ph = plies * (th + (s / R) * twist);
            const ridge = Math.cos(ph);
            const f = noise(ph * 2.2 + id, s * 0.13);
            const z = az + (bz - az) * t + R * flat * Math.sqrt(1 - v * v) + R * 0.1 * ridge + Math.min(R, 5) * 0.13 * (f - 0.5);
            if (z <= H[at]) continue;
            H[at] = z; T[at] = this.now + s - start;
            const f2 = hash((ph * 5) | 0, ((s * 0.3) | 0) + id);
            const k = 1 - grain + grain * 2 * (0.6 * f + 0.4 * f2) + 0.09 * ridge;
            const j = at * 3;
            C[j] = c[0] * k; C[j + 1] = c[1] * k; C[j + 2] = c[2] * k;
          }
        }
        // Loose fibres leave the strand sideways.
        let want = len * fuzz * hair * 2.2;
        while (want > rnd()) {
          want--;
          const t = rnd(), side = rnd() < 0.5 ? -1 : 1;
          const nx = (-dy / len) * side, ny = (dx / len) * side;
          const o = rr(0, 0.95) * R;
          this.hairs.push([ax + dx * t + nx * o, ay + dy * t + ny * o, Math.atan2(ny, nx) + rr(-1.4, 1.4), rr(0.5, 1) * (1 + rnd() * rnd() * 2.6) * Math.min(R, 6) + 1, c]);
        }
        s0 += len;
      }
      this.now += total;
      return this;
    }

    /** Light it. Returns a canvas; what no strand covers is see-through. */
    light({ relief = 1, shade = 0.8, hairs = 1, drop = 0, hairAlpha = 0.42 } = {}) {
      const { w, h, H, C, wrap } = this;
      const cv = new OffscreenCanvas(w, h), g = cv.getContext('2d');
      const img = g.createImageData(w, h), D = img.data;
      const X = wrap ? (x) => ((x % w) + w) % w : (x) => (x < 0 ? 0 : x >= w ? w - 1 : x);
      const Y = wrap ? (y) => ((y % h) + h) % h : (y) => (y < 0 ? 0 : y >= h ? h - 1 : y);
      const floor = Float32Array.from(H, (v) => (v < -999 ? 0 : v));
      const wide = blur(floor, w, h, 6, wrap), near = blur(floor, w, h, 2, wrap), soft = blur(floor, w, h, 1, wrap);
      const lx = -0.55, ly = -0.62, lz = 0.56;
      for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
        const i = y * w + x, z = floor[i], on = H[i] > -999;
        // Shadow cast by whatever stands towards the light.
        let sh = 0;
        for (let k = 1; k <= 9; k++) {
          const q = floor[Y(y - Math.round(k * 0.75)) * w + X(x - Math.round(k * 0.66))] - z - k * 0.62;
          if (q > sh) sh = q;
        }
        sh = clamp(sh / 3.2);
        if (!on) { D[i * 4 + 3] = drop ? 255 * drop * clamp(sh * 0.75 + (wide[i] > 0 ? clamp(wide[i] / 9) * 0.4 : 0)) : 0; D[i * 4] = 18; D[i * 4 + 1] = 12; D[i * 4 + 2] = 8; continue; }
        const il = y * w + X(x - 1), ir = y * w + X(x + 1), iu = Y(y - 1) * w + x, id = Y(y + 1) * w + x;
        // Mostly the softened shape, with a little of the sharp one for fibres.
        let nx = clamp((soft[il] - soft[ir]) * 0.42 + (floor[il] - floor[ir]) * 0.12, -1.7, 1.7) * relief, ny = clamp((soft[iu] - soft[id]) * 0.42 + (floor[iu] - floor[id]) * 0.12, -1.7, 1.7) * relief;
        const n = 1 / Math.hypot(nx, ny, 1);
        nx *= n; ny *= n;
        const lit = clamp((nx * lx + ny * ly + n * lz) * 0.62 + 0.42); // wool scatters light, so it wraps
        const ao = clamp(1 - 0.07 * Math.max(0, wide[i] - z) - 0.08 * Math.max(0, near[i] - z), 0.2, 1);
        const k = Math.min(1.13, (0.4 + 0.76 * lit) * (1 - shade * (1 - ao)) * (1 - 0.42 * shade * sh));
        const rim = Math.pow(1 - n, 2) * 26 * lit; // fuzz catches light at the edges
        const a = i * 3, b = i * 4, dark = 0.75 * (1 - clamp(k)), top = Math.max(C[a], C[a + 1], C[a + 2], 1);
        // Light bounces between fibres of one colour, so shadows get deeper in colour, not grey.
        const lift = k + dark * 0.24;
        for (let q = 0; q < 3; q++) D[b + q] = C[a + q] * lift * Math.pow(C[a + q] / top, dark * 1.1) + rim * (q === 2 ? 0.7 : 1);
        D[b + 3] = 255;
      }
      g.putImageData(img, 0, 0);
      if (hairs) {
        g.lineCap = 'round';
        const off = wrap ? [-1, 0, 1] : [0];
        for (const [x, y, a, len, c] of this.hairs) {
          if (hairs < 1 && rnd() > hairs) continue;
          const bend = rr(-1.3, 1.3), up = rnd();
          const col = up < 0.62 ? mix(c, [255, 250, 238], rr(0.1, 0.42)) : tint(c, rr(0.5, 0.8));
          g.strokeStyle = `rgba(${col.map((v) => v | 0)},${(hairAlpha * rr(0.45, 1.25)).toFixed(3)})`;
          g.lineWidth = rr(0.4, 0.9);
          const ex = x + Math.cos(a + bend) * len, ey = y + Math.sin(a + bend) * len;
          const mx = x + Math.cos(a) * len * 0.6, my = y + Math.sin(a) * len * 0.6;
          for (const ox of off) for (const oy of off) {
            const px = x + ox * w, py = y + oy * h;
            if (wrap && (px < -20 || px > w + 20 || py < -20 || py > h + 20)) continue;
            g.beginPath(); g.moveTo(px, py); g.quadraticCurveTo(mx + ox * w, my + oy * h, ex + ox * w, ey + oy * h); g.stroke();
          }
        }
      }
      if (!wrap) {
        // Shadows and loose fibres arrive with the thread they belong to.
        const { T, now } = this, order = new Float32Array(w * h);
        for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
          const i = y * w + x; let t = T[i];
          if (t < 0 && H[i] < -999) for (let k = 1; k < 12 && t < 0; k += 2) for (const [a, b] of [[-k, -k], [-k, 0], [0, -k], [k, 0], [0, k], [k, k]]) { const X1 = x + a, Y1 = y + b; if (X1 >= 0 && Y1 >= 0 && X1 < w && Y1 < h) t = Math.max(t, T[Y1 * w + X1]); }
          order[i] = now ? Math.max(0, t) / now : 0;
        }
        cv.order = order;
      }
      return cv;
    }
  }

  function blur(src, w, h, r, wrap) {
    const pass = (a, W, HH, dx, dy) => {
      const out = new Float32Array(a.length), n = 2 * r + 1;
      const L = dx ? W : HH, M = dx ? HH : W;
      for (let m = 0; m < M; m++) {
        const at = dx ? (k) => m * W + k : (k) => k * W + m;
        const ix = wrap ? (k) => ((k % L) + L) % L : (k) => (k < 0 ? 0 : k >= L ? L - 1 : k);
        let sum = 0;
        for (let k = -r; k <= r; k++) sum += a[at(ix(k))];
        for (let k = 0; k < L; k++) { out[at(k)] = sum / n; sum += a[at(ix(k + r + 1))] - a[at(ix(k - r))]; }
      }
      return out;
    };
    return pass(pass(src, w, h, 1, 0), w, h, 0, 1);
  }

  // ---------- grounds: what a surface is knitted from ----------
  /** One knit stitch: two legs of a V, tucked in at both ends. */
  function knit(cloth, cx, y, sw, sh, color, { z = 0, lean = 0, fuzz = 0.22, hair = 1, fat = 1 } = {}) {
    const j = () => rr(-0.03, 0.03) * sw;
    const c = tint(rgb(color), rr(0.96, 1.04)), r = sw * 0.225 * fat;
    for (const s of [-1, 1]) {
      const top = [cx + s * sw * 0.4 + lean * sh * 0.5 + j(), y - sh * 0.35, z - r * 0.5];
      const mid = [cx + s * sw * 0.29 + j(), y + sh * 0.32, z + r * 0.35];
      const low = [cx + s * sw * 0.02 - lean * sh * 0.5 + j(), y + sh * 1.12, z - r * 0.35];
      cloth.strand(curve([top, mid, low], Math.max(1.5, sw / 7)), (t) => r * (0.8 + 0.34 * Math.sin(Math.PI * clamp(t * 0.94 + 0.05))), c, { twist: 0.5 * s, fuzz, hair });
    }
  }
  /** A purl bump: a short arch lying across. */
  function purl(cloth, cx, y, sw, sh, color, z = 0) {
    const c = tint(rgb(color), rr(0.9, 1.02)), r = sh * 0.36;
    cloth.strand(curve([[cx - sw * 0.6, y + sh * 0.3, z - r * 0.8], [cx - sw * 0.26, y - sh * 0.16, z + r * 0.4], [cx + sw * 0.26, y - sh * 0.16, z + r * 0.4], [cx + sw * 0.6, y + sh * 0.3, z - r * 0.8]], 2), r, c, { fuzz: 0.18, twist: 0.6 });
  }

  /** Plain knit. `pick(col, row)` may give each stitch its own yarn. */
  function stockinette({ cols = 12, rows = 14, sw = 14, sh = 11, color = '#24452f', pick = null, wrap = true, hairs = 1, fuzz = 0.22 } = {}) {
    const cl = new Cloth(cols * sw, rows * sh, { wrap }).base(tint(rgb(color), 0.45), -sw * 0.3);
    for (let r = wrap ? 0 : -1; r < rows; r++) for (let c = 0; c < cols; c++) knit(cl, (c + 0.5) * sw, r * sh, sw, sh, (pick && pick(c, Math.max(r, 0))) || color, { fuzz });
    return cl.light({ hairs });
  }

  /** Ribbing: raised knit columns with deep gutters. For cuffs: headers, footers. */
  function rib({ cols = 6, rows = 14, sw = 13, sh = 11, gap = 0.75, color = '#24452f' } = {}) {
    const p = sw * (1 + gap), cl = new Cloth(Math.round(cols * p), rows * sh, { wrap: true }).base(tint(rgb(color), 0.5), -sw * 0.6);
    for (let r = 0; r < rows; r++) for (let c = 0; c < cols; c++) {
      purl(cl, (c + 1) * p, r * sh + sh * 0.5, sw * 0.9, sh, tint(rgb(color), 0.85), -sw * 0.42);
      knit(cl, (c + 0.5) * p, r * sh, sw, sh, color, { fat: 1.12, z: sw * 0.1 });
    }
    return cl.light();
  }

  /** Cables: ropes of knit columns crossing over a bumpy purl field. */
  function cable({ sw = 11, sh = 9, rows = 24, color = '#e6d8bd', plain = 5 } = {}) {
    const W = Math.round((6 + plain * 2 + 3) * sw), Hh = rows * sh;
    const cl = new Cloth(W, Hh, { wrap: true }).base(tint(rgb(color), 0.7), -sw * 0.45);
    for (let r = 0; r < rows; r++) for (let c = 0; c * sw < W; c++) purl(cl, (c + 0.5) * sw, (r + 0.5) * sh, sw, sh, tint(rgb(color), 0.95), -sw * 0.35);
    const mid = W * 0.36;
    for (let r = 0; r < rows; r++) {
      const a = (r / rows) * Math.PI * 4;
      for (const side of [0, Math.PI]) {
        const x = mid + Math.sin(a + side) * sw * 1.75, z = Math.cos(a + side) * sw * 0.55;
        const lean = (Math.cos(a + side) * sw * 1.75 * Math.PI * 4) / rows / sh;
        for (const k of [-1, 0, 1]) knit(cl, x + k * sw * 0.86, r * sh, sw, sh, color, { z: z + sw * (0.5 - Math.abs(k) * 0.22), lean: -lean, fat: 1.12 });
      }
      for (const k of [-0.5, 0.5]) knit(cl, W * 0.86 + k * sw, r * sh, sw, sh, color, { z: sw * 0.2, fat: 1.1 });
    }
    return cl.light();
  }

  /** Fair Isle: a chart of letters, one per stitch, each letter a yarn. */
  function chart(rows, yarnsBy, { sw = 14, sh = 11, times = 1 } = {}) {
    return stockinette({ cols: rows[0].length * times, rows: rows.length, sw, sh, fuzz: 0.28, color: yarnsBy[rows[0][0]], pick: (c, r) => yarnsBy[rows[r][c % rows[0].length]] });
  }

  /** Brushed sweatshirt fleece: tiny knit, nearly smooth. The quiet ground for reading. */
  function fleece({ size = 256, color = '#e8dcc6', strength = 1, heather = 0.5 } = {}) {
    const c = rgb(color), cl = new Cloth(size, size, { wrap: true }).base(c, 0, 0.03 * strength);
    const sw = 4, sh = 4;
    for (let y = 0; y < size; y += sh) for (let x = 0; x < size; x += sw) {
      const k = 1 + (rnd() - 0.5) * 0.07 * strength - (rnd() < 0.05 * heather ? 0.05 : 0);
      for (const s of [-1, 1]) cl.strand([[x + 2 + s * 1.5, y - 1, -0.6], [x + 2 + s * 0.4, y + 3.6, 0.2 * strength]], 1.15, tint(c, k), { fuzz: 0, grain: 0.05, plies: 1, twist: 0 });
    }
    for (let i = 0; i < size * size * 0.02 * strength; i++) cl.hairs.push([rnd() * size, rnd() * size, rnd() * 7, rr(5, 17), c]);
    return cl.light({ relief: 0.42 * strength, shade: 0.5, hairAlpha: 0.13 });
  }

  /** Felt: no weave, only matted fibres. For patches. */
  function felt({ w = 220, h = 220, color = '#9b2f2f', wrap = true } = {}) {
    const c = rgb(color), cl = new Cloth(w, h, { wrap }).base(c, 0, 0.1);
    for (let i = 0; i < w * h; i++) cl.H[i] = noise((i % w) * 0.35, ((i / w) | 0) * 0.35) * 0.9;
    for (let i = 0; i < w * h * 0.05; i++) cl.hairs.push([rnd() * w, rnd() * h, rnd() * 7, rr(4, 12), tint(c, rr(0.62, 1.3))]);
    return cl.light({ relief: 0.35, shade: 0.4, hairAlpha: 0.3 });
  }

  // ---------- shapes to work inside ----------
  /** Letters (or anything `draw` paints) as a mask with distance to the edge. */
  function maskOf(w, h, draw) {
    w = Math.ceil(w); h = Math.ceil(h);
    const cv = new OffscreenCanvas(w, h), g = cv.getContext('2d', { willReadFrequently: true });
    g.fillStyle = g.strokeStyle = '#000';
    draw(g);
    const a = g.getImageData(0, 0, w, h).data, m = new Uint8Array(w * h), d = new Float32Array(w * h);
    for (let i = 0; i < w * h; i++) { m[i] = a[i * 4 + 3] > 110 ? 1 : 0; d[i] = m[i] ? 1e4 : 0; }
    const E = Math.SQRT2;
    for (let y = 1; y < h; y++) for (let x = 1; x < w - 1; x++) { const i = y * w + x; if (m[i]) d[i] = Math.min(d[i], d[i - 1] + 1, d[i - w] + 1, d[i - w - 1] + E, d[i - w + 1] + E); }
    for (let y = h - 2; y >= 0; y--) for (let x = w - 2; x > 0; x--) { const i = y * w + x; if (m[i]) d[i] = Math.min(d[i], d[i + 1] + 1, d[i + w] + 1, d[i + w + 1] + E, d[i + w - 1] + E); }
    return { w, h, m, d };
  }

  /** Thin a mask to its centre lines and trace them. */
  function centreLines({ w, h, m }) {
    const s = Uint8Array.from(m);
    for (let changed = true; changed;) {
      changed = false;
      for (const odd of [0, 1]) {
        const kill = [];
        for (let y = 1; y < h - 1; y++) for (let x = 1; x < w - 1; x++) {
          const i = y * w + x;
          if (!s[i]) continue;
          const p = [s[i - w], s[i - w + 1], s[i + 1], s[i + w + 1], s[i + w], s[i + w - 1], s[i - 1], s[i - w - 1]];
          let n = 0, t = 0;
          for (let k = 0; k < 8; k++) { n += p[k]; if (!p[k] && p[(k + 1) % 8]) t++; }
          if (n < 2 || n > 6 || t !== 1) continue;
          if (odd ? p[0] * p[2] * p[6] || p[0] * p[4] * p[6] : p[0] * p[2] * p[4] || p[2] * p[4] * p[6]) continue;
          kill.push(i);
        }
        for (const i of kill) s[i] = 0;
        if (kill.length) changed = true;
      }
    }
    const N = [1, w, -1, -w, 1 + w, w - 1, -1 - w, 1 - w];
    const deg = (i) => N.reduce((n, o) => n + s[i + o], 0);
    const lines = [], used = new Uint8Array(w * h);
    const walk = (i) => {
      const line = [i]; used[i] = 1;
      let px = 0, py = 0;
      for (;;) {
        let best = -1, score = -9;
        for (const o of N) {
          const q = i + o;
          if (!s[q] || used[q]) continue;
          const ox = o === 1 || o === 1 + w || o === 1 - w ? 1 : o === w || o === -w ? 0 : -1, oy = o > 1 ? 1 : o < -1 ? -1 : 0;
          const sc = ox * px + oy * py + (ox && oy ? -0.1 : 0);
          if (sc > score) { score = sc; best = q; }
        }
        if (best < 0) return line;
        const k = line[Math.max(0, line.length - 6)];
        px = (best % w) - (k % w); py = ((best / w) | 0) - ((k / w) | 0);
        const n = Math.hypot(px, py) || 1; px /= n; py /= n;
        used[best] = 1; line.push(best); i = best;
      }
    };
    for (let i = w; i < w * h - w; i++) if (s[i] && !used[i] && deg(i) === 1) lines.push(walk(i));
    for (let i = w; i < w * h - w; i++) if (s[i] && !used[i]) lines.push(walk(i));
    const real = lines.filter((l) => l.length > 5 || !l.some((i) => N.some((o) => s[i + o] && !l.includes(i + o))));
    return real.map((l) => {
      const p = l.map((i) => [i % w, (i / w) | 0]);
      return p.map((_, i) => { let x = 0, y = 0, n = 0; for (let k = -5; k <= 5; k++) { const q = p[i + k]; if (q) { x += q[0]; y += q[1]; n++; } } return [x / n, y / n]; });
    });
  }

  // ---------- ways of putting something on ----------
  /** Chenille: letters of fat looped pile, sewn on. */
  function chenille(mask, color, { yarn = 2.3, puff = 0.62, pile = 1 } = {}) {
    const { w, h, m, d } = mask, cl = new Cloth(w, h), c = rgb(color);
    const gap = yarn * 1.55 / pile, loops = [];
    for (let y = 0; y < h; y += gap) for (let x = 0; x < w; x += gap) {
      const px = x + rr(-gap, gap) * 0.6, py = y + rr(-gap, gap) * 0.6, i = (py | 0) * w + (px | 0);
      if (px < 0 || py < 0 || px >= w || py >= h || !m[i]) continue;
      const e = Math.min(d[i], 16), z = Math.sqrt(1 - (1 - e / 16) ** 2) * 16 * puff + rr(-1, 1) * yarn * 0.7;
      const a = rnd() * 7, R = yarn * rr(0.8, 1.5), pts = [];
      for (let k = 0; k <= 5; k++) { const b = a + k * 0.95; pts.push([px + Math.cos(b) * R, py + Math.sin(b) * R, z + Math.sin((k / 5) * Math.PI) * yarn * 0.8]); }
      loops.push([px + py * 0.25, pts]);
    }
    for (const [, pts] of loops.sort((a, b) => a[0] - b[0])) cl.strand(pts, yarn * rr(0.52, 0.72), tint(c, rr(0.93, 1.06)), { plies: 2, twist: 0.7, fuzz: 0.09, grain: 0.1 });
    return cl.light({ drop: 0.75, shade: 0.72 });
  }

  /** Satin stitch: shiny thread packed side by side, right across each letter. */
  function satin(mask, color, { thread = 1.05, angle = -0.5, lift = 0.5, outline = null, inset = 0, drop = 0.6 } = {}) {
    const { w, h, m, d } = mask, cl = new Cloth(w, h), c = rgb(color);
    const ux = Math.cos(angle), uy = Math.sin(angle), nx = -uy, ny = ux, L = Math.hypot(w, h);
    const inside = (x, y) => x >= 0 && y >= 0 && x < w && y < h && m[(y | 0) * w + (x | 0)];
    for (let k = -L; k < L; k += thread * 1.45) {
      const ox = w / 2 + nx * k, oy = h / 2 + ny * k;
      let from = null;
      for (let t = -L; t <= L; t += 0.7) {
        const on = inside(ox + ux * t, oy + uy * t);
        if (on && from === null) from = t;
        if (!on && from !== null) {
          const e = inset ? -inset : rr(0.2, 1.1), a = from - e, b = t + e, n = Math.max(2, Math.ceil((b - a) / 3)), pts = [], hi = Math.min(5, (b - a) * 0.3) * lift;
          for (let q = 0; q <= n; q++) { const s = q / n; pts.push([ox + ux * (a + (b - a) * s), oy + uy * (a + (b - a) * s), Math.sin(Math.PI * s) * hi + rr(0, 0.25)]); }
          if (b - a > (inset ? 0.2 : 1.4)) cl.strand(pts, thread, tint(c, rr(0.88, 1.1)), { plies: 2, twist: 0.35, fuzz: 0.02, grain: 0.07 });
          from = null;
        }
      }
    }
    if (outline) for (const line of edgeOf(mask)) cl.strand(line.map(([x, y]) => [x, y, 3]), thread * 1.3, outline, { fuzz: 0.05 });
    return cl.light({ drop, hairs: 1 });
  }

  /** The outline of a mask as closed lines. */
  function edgeOf({ w, h, m }) {
    const e = new Uint8Array(w * h);
    for (let y = 1; y < h - 1; y++) for (let x = 1; x < w - 1; x++) { const i = y * w + x; if (m[i] && !(m[i - 1] && m[i + 1] && m[i - w] && m[i + w])) e[i] = 1; }
    return centreLines({ w, h, m: e }).filter((l) => l.length > 6);
  }

  /** Lines worked in yarn: `rope` couched cord, `chain` chain stitch, `running` dashes. */
  function lines(paths, w, h, color, { kind = 'rope', r = 3.2, cloth = null } = {}) {
    const cl = cloth || new Cloth(w, h), c = rgb(color);
    for (const p of paths) {
      if (p.length < 6) { const [x, y] = p[0], q = []; for (let k = 0; k < 14; k++) q.push([x + Math.cos(k * 0.8) * r * 0.7, y + Math.sin(k * 0.8) * r * 0.7, 2 + k * 0.25]); cl.strand(q, r * 0.62, c, { fuzz: 0.4 }); continue; }
      const S = [0];
      for (let i = 1; i < p.length; i++) S.push(S[i - 1] + Math.hypot(p[i][0] - p[i - 1][0], p[i][1] - p[i - 1][1]));
      const len = S[S.length - 1];
      let k = 0;
      const at = (s) => { if (s < S[k]) k = 0; while (k < S.length - 2 && S[k + 1] < s) k++; const t = clamp((s - S[k]) / (S[k + 1] - S[k] || 1)); const a = p[k], b = p[k + 1]; const q = p[Math.min(p.length - 1, k + 3)], o = p[Math.max(0, k - 3)]; return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, Math.atan2(q[1] - o[1], q[0] - o[0])]; };
      if (kind === 'rope') {
        const pts = [];
        for (let s = 0; s <= len; s += 2) { const [x, y] = at(s); pts.push([x, y, 1 + s * 0.004]); }
        cl.strand(pts, r, c, { plies: 3, twist: 0.62, fuzz: 0.55 });
      } else if (kind === 'chain') {
        const step = r * 2.5;
        for (let s = 0; s < len - step * 0.3; s += step) {
          const [x, y, a] = at(s), ux = Math.cos(a), uy = Math.sin(a), q = r * 0.62;
          for (const v of [-1, 1]) cl.strand(curve([[x, y, 0.5], [x + ux * step * 0.62 - uy * v * r * 0.78, y + uy * step * 0.62 + ux * v * r * 0.78, 2.2], [x + ux * step * 1.28, y + uy * step * 1.28, 1.2]], 1.6), q, tint(c, rr(0.93, 1.05)), { plies: 2, fuzz: 0.35 });
        }
      } else {
        const step = r * 7;
        for (let s = r; s < len - r * 2; s += step) {
          const pts = [], e = Math.min(len, s + step * 0.62);
          for (let q = 0; q <= 6; q++) { const [x, y] = at(s + ((e - s) * q) / 6); pts.push([x, y, Math.sin((q / 6) * Math.PI) * r * 1.1 - r * 0.6]); }
          cl.strand(pts, r, c, { plies: 3, twist: 0.7, fuzz: 0.4 });
        }
      }
    }
    return cloth ? cl : cl.light({ drop: 0.7 });
  }

  /** Lay finished pieces over each other: [canvas, x, y, from, to] with when each is made. */
  function assemble(w, h, parts) {
    w = Math.round(w); h = Math.round(h);
    const cv = new OffscreenCanvas(w, h), g = cv.getContext('2d'), order = new Float32Array(w * h);
    for (const [p, x, y, a, b] of parts) {
      g.drawImage(p, x, y);
      const d = p.getContext('2d').getImageData(0, 0, p.width, p.height).data;
      for (let j = 0; j < p.height; j++) for (let i = 0; i < p.width; i++) {
        const k = j * p.width + i, X = i + x, Y = j + y;
        if (d[k * 4 + 3] > 60 && X >= 0 && Y >= 0 && X < w && Y < h) order[Y * w + X] = a + (b - a) * (p.order ? p.order[k] : 0);
      }
    }
    cv.order = order;
    return cv;
  }

  const roundRect = (w, h, pad, rad) => {
    const pts = [], x0 = pad, y0 = pad, x1 = w - pad, y1 = h - pad; rad = Math.min(rad, (x1 - x0) / 2, (y1 - y0) / 2);
    const arc = (cx, cy, a) => { const n = Math.max(3, Math.ceil(rad)); for (let i = 0; i <= n; i++) pts.push([cx + Math.cos(a + (i / n) * Math.PI / 2) * rad, cy + Math.sin(a + (i / n) * Math.PI / 2) * rad]); };
    arc(x1 - rad, y0 + rad, -Math.PI / 2); arc(x1 - rad, y1 - rad, 0); arc(x0 + rad, y1 - rad, Math.PI / 2); arc(x0 + rad, y0 + rad, Math.PI);
    pts.push(pts[0]);
    return pts;
  };
  const along = (p, step) => {
    const out = []; let left = 0;
    for (let i = 1; i < p.length; i++) {
      const dx = p[i][0] - p[i - 1][0], dy = p[i][1] - p[i - 1][1], len = Math.hypot(dx, dy); if (!len) continue;
      let s = left; for (; s < len; s += step) out.push([p[i - 1][0] + (dx * s) / len, p[i - 1][1] + (dy * s) / len, dx / len, dy / len]);
      left = s - len;
    }
    return out;
  };

  /** A patch: felt with a thick overlocked edge. `edge`: merrow, blanket, running. */
  function patch(w, h, color, trim, { radius = 14, edge = 'merrow', thick = 5, material = 'felt', hollow = false } = {}) {
    w = Math.round(w); h = Math.round(h);
    const pad = thick + 5, cl = new Cloth(w, h), c = rgb(color), t = rgb(trim);
    const m = maskOf(w, h, (g) => { g.beginPath(); g.roundRect(pad, pad, w - pad * 2, h - pad * 2, radius); g.fill(); }).m;
    if (!hollow) for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
      const i = y * w + x; if (!m[i]) continue;
      const n = noise(x * 0.35, y * 0.35), tw = material === 'twill' ? ((x + y * 2) % 7 < 3.5 ? 0.9 : 0) : 0;
      cl.H[i] = 3 + n * 0.8 + tw;
      const k = 0.93 + n * 0.1 + (rnd() - 0.5) * 0.08; cl.C.set([c[0] * k, c[1] * k, c[2] * k], i * 3);
      if (material !== 'twill' && rnd() < 0.045) cl.hairs.push([x, y, rnd() * 7, Math.min(rr(3, 11), x - pad, y - pad, w - pad - x, h - pad - y), tint(c, rr(0.65, 1.3))]);
    }
    const path = roundRect(w, h, pad, radius);
    if (edge === 'merrow') for (const [x, y, dx, dy] of along(path, 4.3)) {
      const nx = dy, ny = -dx, s = rr(-0.7, 0.7);
      cl.strand(curve([[x - nx * thick, y - ny * thick, 2], [x + dx * 2.4, y + dy * 2.4, 3 + thick * 0.38], [x + nx * thick * 0.8 + dx * 4.4 + s, y + ny * thick * 0.8 + dy * 4.4 + s, 0]], 1.8), 2.5, tint(t, rr(0.88, 1.1)), { plies: 2, fuzz: 0.16, twist: 0.7 });
    } else if (edge === 'blanket') {
      const p = along(path, 15);
      cl.strand(path.map(([x, y]) => [x, y, 4]), 2, t, { fuzz: 0.35 });
      for (const [x, y, dx, dy] of p) cl.strand(curve([[x + dy, y - dx, 4], [x - dy * 6, y + dx * 6, 7], [x - dy * 13, y + dx * 13, 3]], 2), 2, t, { fuzz: 0.35 });
    } else lines([roundRect(w, h, pad + 8, radius - 3)], w, h, trim, { kind: 'running', r: 1.7, cloth: { strand: (q, r, col, o) => cl.strand(q.map((v) => [v[0], v[1], v[2] + 5.2]), r, col, o) } });
    return cl.light({ drop: 0.85 });
  }

  /** A real button, sewn on through four holes. */
  function button(size, color, thread) {
    size = Math.round(size);
    const cl = new Cloth(size, size), c = rgb(color), R = size / 2 - 3, m = size / 2;
    for (let y = 0; y < size; y++) for (let x = 0; x < size; x++) {
      const d = Math.hypot(x - m, y - m); if (d > R) continue;
      const hole = [-1, 1].some((a) => [-1, 1].some((b) => Math.hypot(x - m - a * R * 0.24, y - m - b * R * 0.24) < R * 0.13));
      cl.H[y * size + x] = hole ? -3 : 4 + (d > R * 0.72 ? 2.4 * Math.sin(((d / R - 0.72) / 0.28) * Math.PI) : 0);
      cl.C.set(tint(c, hole ? 0.35 : 0.97 + 0.06 * noise(x * 0.1, y * 0.5)), (y * size + x) * 3);
    }
    const q = R * 0.24;
    if (thread) for (const v of [-1, 1]) for (const o of [-0.7, 0.7]) cl.strand(curve([[m - q, m - q * v + o, 2], [m, m + o, 7], [m + q, m + q * v + o, 2]], 1.5), Math.max(1.2, R * 0.09), thread, { fuzz: 0.1, plies: 2 });
    return cl.light({ drop: 0.8, hairs: 1 });
  }

  // ---------- pictures ----------
  function pixels(src, w, h) {
    const cv = new OffscreenCanvas(w, h), g = cv.getContext('2d', { willReadFrequently: true });
    g.imageSmoothingQuality = 'high'; g.drawImage(src, 0, 0, w, h);
    return g.getImageData(0, 0, w, h).data;
  }
  /** A shop only has so many yarns: the `n` that suit the picture best. */
  function yarns(data, n) {
    const px = []; for (let i = 0; i < data.length; i += 4) px.push([data[i], data[i + 1], data[i + 2]]);
    let k = [px[(rnd() * px.length) | 0]];
    const dist = (a, b) => (a[0] - b[0]) ** 2 * 0.8 + (a[1] - b[1]) ** 2 * 1.3 + (a[2] - b[2]) ** 2 * 0.6;
    while (k.length < n) { let best = null, far = -1; for (let t = 0; t < 400; t++) { const p = px[(rnd() * px.length) | 0]; const q = Math.min(...k.map((c) => dist(c, p))) * rr(0.3, 1); if (q > far) { far = q; best = p; } } k.push(best); }
    for (let it = 0; it < 9; it++) {
      const s = k.map(() => [0, 0, 0, 0]);
      for (const p of px) { let b = 0, bd = 1e9; for (let i = 0; i < k.length; i++) { const q = dist(k[i], p); if (q < bd) { bd = q; b = i; } } s[b][0] += p[0]; s[b][1] += p[1]; s[b][2] += p[2]; s[b][3]++; }
      k = k.map((c, i) => (s[i][3] ? s[i].slice(0, 3).map((v) => v / s[i][3]) : c));
    }
    return { list: k, nearest: (p) => k.reduce((a, c) => (dist(c, p) < dist(a, p) ? c : a)) };
  }
  /** Knitted into the cloth: one stitch, one colour. */
  function intarsia(src, w, h, { sw = 7, sh = 6, colors = 14 } = {}) {
    const cols = Math.round(w / sw), rows = Math.round(h / sh), d = pixels(src, cols, rows), y = yarns(d, colors);
    return stockinette({ cols, rows, sw, sh, wrap: false, color: '#5a4a3c', fuzz: 0.13, pick: (c, r) => { const i = (r * cols + c) * 4; return y.nearest([d[i], d[i + 1], d[i + 2]]); } });
  }
  /** Thread painting: long and short stitches that follow the shapes. */
  function embroider(src, w, h, { colors = 26, thread = 1.25, density = 1, mask = null } = {}) {
    w = Math.round(w); h = Math.round(h);
    const d = pixels(src, w, h), y = yarns(pixels(src, 72, 72), colors), g = new Float32Array(w * h);
    for (let i = 0; i < w * h; i++) g[i] = d[i * 4] * 0.3 + d[i * 4 + 1] * 0.59 + d[i * 4 + 2] * 0.11;
    const jx = new Float32Array(w * h), jy = new Float32Array(w * h), e = new Float32Array(w * h), s = blur(g, w, h, 1, false);
    for (let b = 1; b < h - 1; b++) for (let a = 1; a < w - 1; a++) { const i = b * w + a, u = s[i + 1] - s[i - 1], v = s[i + w] - s[i - w]; jx[i] = u * u - v * v; jy[i] = 2 * u * v; e[i] = Math.hypot(u, v); }
    const X = blur(blur(jx, w, h, 5), w, h, 5), Y = blur(blur(jy, w, h, 5), w, h, 5), edge = blur(e, w, h, 2);
    const cl = new Cloth(w, h).base('#cdbfa6', -2), jobs = [], sum = (q) => q[0] + q[1] + q[2], rank = new Map([...y.list].sort((a, b) => sum(a) - sum(b)).map((q, i) => [q, i]));
    for (const [len, gap, z] of [[17, 3.1, 0], [10, 2.6, 0.9], [6, 2.5, 1.8]]) {
      for (let b = 0; b < h; b += gap / density) for (let a = 0; a < w; a += gap / density) {
        const x = a + rr(-gap, gap), yy = b + rr(-gap, gap), i = clamp(Math.round(yy), 0, h - 1) * w + clamp(Math.round(x), 0, w - 1);
        if (mask && !mask[i]) continue;
        if (len === 6 && edge[i] < 9) continue;
        if (len === 10 && edge[i] < 3 && rnd() < 0.5) continue;
        const flat = Math.hypot(X[i], Y[i]) < 3, th = (flat ? 0.6 + noise(x * 0.008, yy * 0.008) * 1.6 : Math.atan2(Y[i], X[i]) / 2 + Math.PI / 2) + rr(-0.13, 0.13);
        const L = (len * rr(0.6, 1.15)) / 2, c = y.nearest([d[i * 4], d[i * 4 + 1], d[i * 4 + 2]]);
        const col = tint(mix(c, [d[i * 4], d[i * 4 + 1], d[i * 4 + 2]], 0.35), rr(0.93, 1.07));
        jobs.push([rank.get(c) * 1e4 + Math.round(yy / 24) * 100 + x / w, [[x - Math.cos(th) * L, yy - Math.sin(th) * L, z - 0.8], [x, yy, z + 1.1], [x + Math.cos(th) * L, yy + Math.sin(th) * L, z - 0.8]], col]);
      }
    }
    for (const [, pts, col] of jobs.sort((a, b) => a[0] - b[0])) cl.strand(pts, thread, col, { plies: 2, twist: 0.4, fuzz: 0.012, grain: 0.09 });
    return cl.light({ shade: 0.62 });
  }

  globalThis.Yarn = { Cloth, curve, knit, purl, stockinette, rib, cable, chart, fleece, felt, maskOf, centreLines, edgeOf, chenille, satin, lines, patch, assemble, button, intarsia, embroider, roundRect, reseed, rgb, tint, mix };
})();
