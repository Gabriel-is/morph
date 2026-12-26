// The notebook: one list of what happened, in order. Pages, clips and notes
// are all entries, so the trail, the notebook and the export are three views
// of the same thing. Entries are only added; a change is a new entry, which is
// also the shape docs/design/sync.md needs.
import { appendFileSync, existsSync, readFileSync } from 'node:fs';
import { linkTo } from './clip.js';

export class Notebook {
  #file;
  entries = [];
  constructor(file) {
    this.#file = file;
    if (existsSync(file)) this.entries = readFileSync(file, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l));
  }
  #add(e) {
    const entry = { id: crypto.randomUUID(), at: Date.now(), ...e };
    this.entries.push(entry);
    appendFileSync(this.#file, `${JSON.stringify(entry)}\n`, { mode: 0o600 });
    return entry;
  }
  /** `from`: the visit whose link led here. */
  visit(url, title, from) { return this.#add({ kind: 'visit', url, title, from }); }
  clip(c, visit, use = '') { return this.#add({ kind: 'clip', ...c, link: linkTo(c), visit, use }); }
  note(text, visit) { return this.#add({ kind: 'note', text, visit }); }
  change(id, fields) { return this.#add({ kind: 'change', of: id, fields }); }

  /** Entries with their changes applied, without the deleted ones. */
  now() {
    const all = new Map();
    for (const e of this.entries) {
      if (e.kind !== 'change') all.set(e.id, { ...e });
      else if (all.has(e.of)) Object.assign(all.get(e.of), e.fields);
    }
    return [...all.values()].filter((e) => !e.gone);
  }

  /** Pages in order, each with what you took from it and where you came from.
   * Going back to a page isn't a new stop. */
  trail() {
    const stops = new Map(), of = new Map();
    for (const e of this.now()) {
      if (e.kind === 'visit') {
        const key = e.url.split('#')[0];
        if (!stops.has(key)) stops.set(key, { id: e.id, url: key, title: e.title, at: e.at, times: 0, took: [], from: of.get(e.from)?.id });
        const s = stops.get(key);
        s.times++;
        s.title = e.title || s.title;
        of.set(e.id, s);
      } else of.get(e.visit)?.took.push(e);
    }
    return [...stops.values()];
  }

  markdown(name) {
    const out = [`# ${name}`, ''];
    const clean = (s) => s.replace(/[\\`*_[\]<>]/g, '\\$&');
    for (const s of this.trail().filter((x) => x.took.length)) {
      out.push(`## [${clean(s.title || s.url)}](${s.url})`, '');
      for (const t of s.took) {
        if (t.kind === 'note') out.push(clean(t.text), '');
        else out.push(...t.text.split('\n').map((l) => `> ${clean(l)}`), '>', `> [${clean(t.part || 'Source')}](${t.link})${t.use ? ` · ${clean(t.use)}` : ''}`, '');
      }
    }
    out.push('## Pages visited', '', ...this.trail().map((s) => `1. [${clean(s.title || s.url)}](${s.url})`), '');
    return out.join('\n');
  }
}
