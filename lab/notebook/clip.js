// Runs in the page, in a world of its own: turns the selection into a clip.
// The notebook itself never enters the page, so a site can't read your notes.
export const pickUp = () => {
  const s = getSelection();
  if (!s.rangeCount || s.isCollapsed) return null;
  const field = document.activeElement;
  if (field?.matches?.('input, textarea')) return null; // what you typed isn't a source
  const tidy = (t) => t.replace(/\s+/g, ' ').trim();
  const text = s.toString().replace(/[^\S\n]+/g, ' ').replace(/\n{3,}/g, '\n\n').trim();
  const r = s.getRangeAt(0);
  // The words around it, from the same paragraph: a link can't match across two.
  const block = (n) => { let e = n.nodeType === 1 ? n : n.parentElement; while (e.parentElement && getComputedStyle(e).display.startsWith('inline')) e = e.parentElement; return e; };
  const around = (back) => {
    const x = document.createRange();
    x.selectNodeContents(block(back ? r.startContainer : r.endContainer));
    back ? x.setEnd(r.startContainer, r.startOffset) : x.setStart(r.endContainer, r.endOffset);
    const t = tidy(x.toString());
    return back ? t.slice(-60) : t.slice(0, 60);
  };
  // The nearest heading above says which part of the page it's from.
  let part = '';
  for (const h of document.querySelectorAll('h1, h2, h3, h4')) {
    if (!(h.compareDocumentPosition(r.startContainer) & Node.DOCUMENT_POSITION_FOLLOWING)) break;
    if (h.getClientRects().length) part = tidy(h.innerText.replace(/\[edit\]/, ''));
  }
  const meta = (...names) => names.map((n) => document.querySelector(`meta[property="${n}"], meta[name="${n}"]`)?.content).find(Boolean) ?? '';
  return { text, before: around(true), after: around(false), part, title: document.title, url: location.href, author: meta('author', 'article:author'), published: meta('article:published_time', 'date') };
};

const part = (s) => encodeURIComponent(s).replace(/-/g, '%2D');

/** A link that opens the page at the quote and marks it. It's a web standard
 * (text fragments), so it also works in Safari, Chrome and Firefox. */
export function linkTo(clip) {
  const url = clip.url.split('#')[0];
  // A match can't run across paragraphs, but "from … to …" can.
  const lines = clip.text.split('\n').map((l) => l.trim()).filter(Boolean);
  const words = lines.join(' ').split(' ');
  if (lines.length === 1 && words.length <= 12) {
    // Short quotes can be there twice; the words around say which one.
    const b = clip.before.split(' ').slice(-3).join(' ');
    const a = clip.after.split(' ').slice(0, 3).join(' ');
    return `${url}#:~:text=${b ? `${part(b)}-,` : ''}${part(lines[0])}${a ? `,-${part(a)}` : ''}`;
  }
  const [first, last] = [lines[0].split(' '), lines.at(-1).split(' ')];
  const n = lines.length === 1 ? Math.min(5, first.length >> 1) : 5;
  return `${url}#:~:text=${part(first.slice(0, n).join(' '))},${part(last.slice(-n).join(' '))}`;
}
/** Plainer, for when the words around it stop it from matching. */
export const plainLinkTo = (clip) => linkTo({ ...clip, before: '', after: '' });

// Morph's own way back to a quote, for when a link can't do it: runs in the
// page, in a world of its own, and doesn't care how the page is built.
export const findAgain = (c) => {
  const flat = [], places = [];
  const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let n; (n = w.nextNode());) {
    if (n.parentElement.closest('script, style, noscript, template') || !n.parentElement.getClientRects().length) continue;
    for (let i = 0; i < n.data.length; i++) if (/\S/.test(n.data[i])) { flat.push(n.data[i]); places.push([n, i]); }
  }
  // Without any spaces, so it doesn't matter where the page breaks its lines.
  const page = flat.join(''), bare = (t) => t.replace(/\s+/g, '');
  const [q, b, a] = [bare(c.text), bare(c.before), bare(c.after)];
  let best = -1, most = -1;
  for (let i = page.indexOf(q); i >= 0 && q; i = page.indexOf(q, i + 1)) {
    let same = 0;
    for (let k = 1; k <= b.length && page[i - k] === b.at(-k); k++) same++;
    for (let k = 0; k < a.length && page[i + q.length + k] === a[k]; k++) same++;
    if (same > most) [best, most] = [i, same];
  }
  if (best < 0) return false;
  const r = document.createRange();
  r.setStart(...places[best]);
  const [n, i] = places[best + q.length - 1];
  r.setEnd(n, i + 1);
  const s = getSelection(); s.removeAllRanges(); s.addRange(r);
  n.parentElement.scrollIntoView({ block: 'center', behavior: 'instant' });
  return true;
};
