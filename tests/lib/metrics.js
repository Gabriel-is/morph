// Token measurements for snapshot formats on fixture pages.
import { getEncoding } from 'js-tiktoken';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { FIXTURES } from './harness.js';

export const METRIC_PAGES = ['form.html', 'article.html', 'shop.html', 'dashboard.html', 'docs.html'];
const enc = getEncoding('o200k_base');
export const tokens = (s) => enc.encode(s).length;

/** Measure one page loaded in `morph` (bridge client `mcp`). */
export async function measure(morph, mcp, site, file) {
  await mcp.tool('navigate', { url: site.url(file) });
  const browser = await morph.connectPlaywright();
  try {
    const page = browser.contexts().flatMap((c) => c.pages()).find((p) => p.url() === site.url(file));
    const cdp = await page.context().newCDPSession(page);
    const { nodes } = await cdp.send('Accessibility.getFullAXTree');
    const raw = JSON.stringify(nodes);
    const aria = await page.locator('body').ariaSnapshot();
    // Page lines only, like ariaSnapshot. `wire` is the whole reply, with the
    // untrusted-content fence and title line (~55 tokens, security bite 7).
    const call = (mode) => mcp.client.callTool({ name: 'snapshot', arguments: { mode } });
    const fullReply = await call('full');
    const full = fullReply.structuredContent.snapshot;
    const wire = fullReply.content[0].text;
    const interactive = (await call('interactive')).structuredContent.snapshot;
    return {
      page: file,
      html: tokens(readFileSync(join(FIXTURES, file), 'utf8')),
      raw: tokens(raw),
      rawNodes: nodes.length,
      aria: tokens(aria),
      full: tokens(full),
      wire: tokens(wire),
      interactive: tokens(interactive),
      refs: (full.match(/ ref=e\d+/g) ?? []).length,
    };
  } finally {
    await browser.close();
  }
}
