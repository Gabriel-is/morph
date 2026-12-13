// Task 1: the Rust + CEF shell loads a URL and exposes CDP.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { chromium } from 'playwright-core';
import { launchMorph, serveFixtures } from '../lib/harness.js';

test('Playwright connectOverCDP reads the page title', async (t) => {
  const site = await serveFixtures();
  t.after(() => site.close());
  const morph = await launchMorph({ url: site.url('hello.html') });
  t.after(() => morph.close());

  const browser = await chromium.connectOverCDP(morph.cdpUrl);
  t.after(() => browser.close());

  const pages = browser.contexts().flatMap((c) => c.pages());
  const page = pages.find((p) => p.url() === site.url('hello.html'));
  assert.ok(page, `fixture page not found among: ${pages.map((p) => p.url()).join(', ')}`);
  await page.waitForLoadState('load');
  assert.equal(await page.title(), 'Morph Fixture: Hello');
  assert.equal(await page.locator('h1').textContent(), 'Hello from Morph');
});
