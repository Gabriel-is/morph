// Token measurements for snapshot formats on fixture pages.
import { chromium } from 'playwright-core';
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
  const browser = await chromium.connectOverCDP(morph.cdpUrl);
  try {
    const page = browser.contexts().flatMap((c) => c.pages()).find((p) => p.url() === site.url(file));
    const cdp = await page.context().newCDPSession(page);
    const { nodes } = await cdp.send('Accessibility.getFullAXTree');
    const raw = JSON.stringify(nodes);
    const aria = await page.locator('body').ariaSnapshot();
    const text = async (mode) => (await mcp.client.callTool({ name: 'snapshot', arguments: { mode } })).content[0].text;
    const full = await text('full');
    const interactive = await text('interactive');
    return {
      page: file,
      html: tokens(readFileSync(join(FIXTURES, file), 'utf8')),
      raw: tokens(raw),
      rawNodes: nodes.length,
      aria: tokens(aria),
      full: tokens(full),
      interactive: tokens(interactive),
      refs: (full.match(/ ref=e\d+/g) ?? []).length,
    };
  } finally {
    await browser.close();
  }
}
