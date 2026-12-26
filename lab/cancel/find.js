// Which of a page's links are ways to cancel, reach someone, find a job or complain.
export const KINDS = ['cancel', 'contact', 'careers', 'complain'];
export const MOST = 3;

/** The same link in the menu and the footer is one; one you can see wins. */
export function once(all) {
  const by = new Map();
  for (const c of all) {
    // The buttons of cookie dialogs say "Cancel" too, and go nowhere.
    if (/^(cancel|close|clear|apply|back|yes|no)$/i.test(c.text) && !c.href) continue;
    const k = `${c.text.toLowerCase()} ${c.href}`;
    if (!by.get(k) || (c.visible && !by.get(k).visible)) by.set(k, c);
  }
  return [...by.values()];
}

const RULES = {
  cancel: [
    [9, /^(manage or )?cancel (my |your )?(\w+ )?(subscription|membership|plan|service|account)s?$/i, 'text'],
    [8, /\/cancel(plan|-?(my-)?(subscription|membership|service|account))?(\/|$)/i, 'path'],
    [5, /\bcancel|unsubscribe|end (my |your )?(membership|subscription)|terminate/i, 'text'],
    [5, /manage (my |your )?(plan|subscription|membership)/i, 'text'],
    [3, /\bcancel/i, 'near'],
    [3, /(delet|clos)(e|ing) (my|your) (\w+ )?account/i, 'text'],
    // About cancelling, but not where you do it.
    [-6, /charged|charges|after cancel|cancel(l?ed|lation)|restart|reactivat|trouble|refund|policy|order\b/i, 'text'],
  ],
  contact: [
    [9, /^contact( \w+){0,3}$|get in touch|customer (care|service)|contact.*(care|support)/i, 'text'],
    [8, /^(tel|mailto):/i, 'href'],
    [7, /^[\d+(][\d()+. A-Z-]{8,}$/, 'text'],
    [6, /@[\w-]+\.\w/, 'text'],
    [6, /\bchat (with|now)|ask .*assistant|need help|call us/i, 'text'],
    [6, /\/contact-?(us)?(\/|$)|customer-(service|care)/i, 'path'],
    // Numbers that only sell.
    [-9, /call to (order|buy)|sales|press|media|advertis|investor/i, 'text'],
  ],
  careers: [
    [9, /^(careers?|jobs?|work (with|for|at) \w+|join our team|we.?re hiring)( at \w+)?$/i, 'text'],
    [6, /^\/?(careers?|jobs?)(\/|\.|$)/i, 'path'],
    [6, /\/\/(careers?|jobs?)\./i, 'href'],
  ],
  complain: [
    [9, /complain|ombuds|bbb\.org/i, 'text'],
    [9, /complain|bbb\.org/i, 'href'],
    [6, /give feedback|send feedback|dispute|report (a|this) (problem|business)/i, 'text'],
  ],
};

export function byRules(all, most = MOST, least = 3) {
  const out = {};
  for (const kind of KINDS) {
    out[kind] = once(all).map((c) => {
      let path = '';
      try { path = new URL(c.href).pathname; } catch {}
      const on = { ...c, path };
      let n = 0;
      for (const [points, re, where] of RULES[kind]) if (re.test(on[where] ?? '')) n += points;
      return { c, n: c.part === 'main' && n ? n + 1 : n };
    }).filter((x) => x.n >= least).sort((a, b) => b.n - a.n).slice(0, most).map((x) => x.c.id);
  }
  return out;
}


/** What a model reads: one short line per link. */
export const lines = (all) => once(all).map((c) => {
  let to = c.href;
  try { const u = new URL(c.href); to = /^http/.test(u.protocol) ? u.host.replace(/^www\./, '') + u.pathname.slice(0, 80) : c.href; } catch {}
  const near = c.near && c.near !== c.text ? c.near.slice(0, 120) : '';
  return `${c.id} | ${c.text.slice(0, 80)} | ${to} | ${near}`;
}).join('\n');

/** Links worth a small question each, for a model that can't read a long list. */
const MAYBE = {
  cancel: /cancel|account|plan\b|billing|subscription|membership|unsubscribe/i,
  contact: /contact|help|support|customer|chat|call|assistant|touch|faq|concierge|^[\d+(][\d()+. A-Z-]{8,}$|@/i,
  careers: /career|job|work (with|for|at)|hiring|join our/i,
  complain: /complain|feedback|dispute|ombuds|bbb/i,
};
export function shortlist(all, kind, most = 12) {
  const first = byRules(all, 99)[kind];
  return [...new Set([...first, ...once(all).filter((c) => MAYBE[kind].test(c.text)).map((c) => c.id)])].slice(0, most);
}

/** Links whose every word says it. The model misses one of these now and then; these never are wrong. */
const SURE = {
  cancel: /^(manage or )?(cancel|end) (my |your )?(subscription|membership|plan|service)$/i,
  contact: /^contact( (us|support|customer (care|service)))?$/i,
  careers: /^([\w-]+ )?(careers|jobs)$/i,
  complain: /^(make|file|submit) a complaint$|^complaints$/i,
};
/** What the model picked, then what says so outright. */
export function together(all, picked) {
  // Asked for complaint routes, the model makes some up. The rules don't.
  const out = { complain: byRules(all).complain };
  for (const k of ['cancel', 'contact', 'careers']) {
    const got = (picked[k] ?? []).map((id) => all.find((c) => c.id === id));
    for (const c of once(all)) if (SURE[k].test(c.text) && !got.some((g) => g.text.toLowerCase() === c.text.toLowerCase())) got.push(c);
    out[k] = got.slice(0, MOST).map((c) => c.id);
  }
  return out;
}
