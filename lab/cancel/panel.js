// Runs in the page, in a world of its own, after collect(). Shows what was found.
// It never clicks, opens, sends or changes anything: "Show me" only scrolls and draws a ring.
export const panel = ({ all, found, name }) => {
  const els = globalThis[Symbol.for('morph')];
  document.querySelector('morph-finder')?.remove();
  const host = document.createElement('morph-finder');
  host.style.cssText = 'all: initial; position: fixed; inset: 0; z-index: 2147483647; pointer-events: none;';
  const root = host.attachShadow({ mode: 'closed' });
  const css = new CSSStyleSheet();
  css.replaceSync(`
    * { box-sizing: border-box; }
    aside { pointer-events: auto; position: fixed; top: 16px; right: 16px; width: 330px; max-height: calc(100vh - 32px); overflow: auto; padding: 16px 18px; border-radius: 14px; background: #fff; color: #1d1d1f; font: 14px/1.4 system-ui; box-shadow: 0 8px 40px #0005; }
    h1 { font-size: 15px; margin: 0 0 4px; } h2 { font-size: 13px; margin: 16px 0 4px; }
    p { margin: 4px 0; } .soft { color: #6e6e73; font-size: 12px; overflow-wrap: anywhere; }
    .item { padding: 7px 0; border-top: 1px solid #0001; display: grid; grid-template-columns: 1fr auto; gap: 2px 10px; }
    .item b { font-weight: 600; } .item .soft { grid-column: 1 / -1; }
    button { font: inherit; font-size: 12px; border: 0; border-radius: 8px; padding: 3px 9px; background: #0071e3; color: #fff; align-self: start; }
    .shut { position: absolute; top: 12px; right: 12px; background: #0000; color: #6e6e73; font-size: 16px; }
    .ring { position: fixed; border: 3px solid #0071e3; border-radius: 8px; box-shadow: 0 0 0 4px #0071e340; }
    @media (prefers-color-scheme: dark) { aside { background: #242426; color: #f5f5f7; } .soft, .shut { color: #a1a1a6; } .item { border-color: #fff2; } }`);
  root.adoptedStyleSheets = [css];
  const make = (tag, text, cls) => { const e = document.createElement(tag); if (text) e.textContent = text; if (cls) e.className = cls; return e; };
  const box = make('aside');
  const shut = make('button', '×', 'shut'); shut.ariaLabel = 'Close';
  shut.addEventListener('click', () => host.remove());
  box.append(shut, make('h1', name), make('p', 'What this page says about leaving and getting help. Morph hasn’t clicked anything.', 'soft'));

  const ring = make('div', '', 'ring'); ring.style.display = 'none';
  let shown;
  const follow = () => {
    if (!shown || !host.isConnected) return;
    const r = shown.getBoundingClientRect();
    ring.style.cssText = `left:${r.left - 6}px;top:${r.top - 6}px;width:${r.width + 12}px;height:${r.height + 12}px`;
    requestAnimationFrame(follow);
  };
  const words = (e) => (e?.innerText || e?.getAttribute('aria-label') || '').replace(/\s+/g, ' ').trim().slice(0, 50);
  /** What the person has to open to see it. */
  const behind = (e) => {
    for (let n = e; n; n = n.parentElement ?? n.getRootNode().host) {
      if (n.matches?.('details:not([open])')) return words(n.querySelector('summary'));
      const by = n.id && document.querySelector(`[aria-controls="${CSS.escape(n.id)}"]`);
      if (by && by.checkVisibility()) return words(by);
    }
    return '';
  };
  const goes = (c) => {
    if (/^(tel|mailto):/.test(c.href)) return decodeURI(c.href.replace(/^\w+:/, '').split('?')[0]);
    try { const u = new URL(c.href); return /^http/.test(u.protocol) && u.href.split('#')[0] !== location.href.split('#')[0] ? `Goes to ${u.host.replace(/^www\./, '')}${u.pathname.length > 1 ? u.pathname : ''}` : ''; } catch { return ''; }
  };
  const section = (title, ids, none) => {
    box.append(make('h2', title));
    if (!ids.length) return box.append(make('p', none, 'soft'));
    for (const id of ids) {
      const c = all[id], e = els[id], row = make('div', '', 'item');
      row.append(make('b', c.text));
      if (e.checkVisibility({ visibilityProperty: true, opacityProperty: true })) {
        const b = make('button', 'Show me');
        b.addEventListener('click', (ev) => {
          if (!ev.isTrusted) return;
          e.scrollIntoView({ block: 'center' }); shown = e; follow();
        });
        row.append(b);
      } else { const o = behind(e); row.append(make('span', o ? `The page keeps this under “${o}”.` : 'The page keeps this hidden until you open one of its menus.', 'soft')); }
      for (const t of [goes(c), c.written || c.text.match(/^[\d(+]/) || !c.href ? c.near : '']) if (t) row.append(make('span', t.slice(0, 140), 'soft'));
      box.append(row);
    }
  };
  section('Cancel', found.cancel, 'Nothing on this page. It may be on your account page, or the company may only take it by phone or chat.');
  const other = [...new Set(all.filter((c) => /^(pause|downgrade|skip|switch)\b/i.test(c.text) && c.text.length < 40).map((c) => c.text))].slice(0, 3);
  if (other.length) box.append(make('p', `Not the same as cancelling: ${other.map((t) => `“${t}”`).join(', ')}.`, 'soft'));
  section('Contact', found.contact, 'Nothing on this page.');
  section('Careers', found.careers, 'Nothing on this page.');
  section('Complain', found.complain, 'Nothing on this page.');
  const bbb = make('a', `Look up ${name} at the Better Business Bureau`);
  bbb.href = `https://www.bbb.org/search?find_country=USA&find_text=${encodeURIComponent(name)}`; bbb.target = '_blank'; bbb.rel = 'noreferrer noopener';
  const row = make('p'); row.append(bbb);
  box.append(row, make('p', 'Morph added this one. It isn’t from the page.', 'soft'));
  root.append(ring, box); document.documentElement.append(host);
  // Only for the checks: a closed root is out of the page's reach, and this world too.
  globalThis[Symbol.for('morph panel')] = root;
};
