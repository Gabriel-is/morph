#!/usr/bin/env node
// Is a newer stable CEF out than the one Morph is built with? Exits 1 if so.
//   node scripts/cef-check.mjs
import { readFileSync } from 'node:fs';

const get = async (url) => {
  const r = await fetch(url, { headers: { 'user-agent': 'morph-cef-check' }, signal: AbortSignal.timeout(60000) });
  if (!r.ok) throw new Error(`${url}: ${r.status}`);
  return r.json();
};
const newer = (a, b) => {
  const [x, y] = [a, b].map((v) => v.split('.').map(Number));
  const i = x.findIndex((n, k) => n !== y[k]);
  return i >= 0 && x[i] > y[i];
};

const lock = readFileSync(new URL('../Cargo.lock', import.meta.url), 'utf8');
const ours = /name = "cef-dll-sys"\nversion = "[^"+]+\+([\d.]+)"/.exec(lock)?.[1];
if (!ours) throw new Error("no cef-dll-sys version in Cargo.lock");

const { versions } = (await get('https://cef-builds.spotifycdn.com/index.json')).macosarm64;
const mine = versions.find((v) => v.cef_version.startsWith(`${ours}+`));
if (!mine) throw new Error(`CEF ${ours} isn't in CEF's list`);
const best = versions.filter((v) => v.channel === 'stable').reduce((a, b) => (newer(b.chromium_version, a.chromium_version) ? b : a), mine);
if (best === mine) {
  console.log(`Up to date: CEF ${ours}, Chromium ${mine.chromium_version}, is the newest stable.`);
} else {
  const { versions: crates } = await get('https://crates.io/api/v1/crates/cef');
  const crate = crates.find((c) => !c.yanked && c.num.endsWith(`+${best.cef_version.split('+')[0]}`));
  console.log(`Update Morph: CEF ${best.cef_version} is out (Chromium ${best.chromium_version}). Morph has ${ours} (Chromium ${mine.chromium_version}).`);
  console.log(crate ? `cef-rs has it: ${crate.num}` : "cef-rs, which Morph builds on, doesn't have it yet.");
  process.exitCode = 1;
}
