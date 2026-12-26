// Talking to Morph's control socket with no library in between.
import { createConnection } from 'node:net';

export const within = (what, promise, ms = 10000) => {
  let timer;
  const late = new Promise((_, no) => { timer = setTimeout(() => no(new Error(`${what}: nothing after ${ms} ms`)), ms); });
  return Promise.race([promise, late]).finally(() => clearTimeout(timer));
};

/** A raw CDP client on Morph's socket that remembers every event. */
export async function client(t, morph) {
  const c = createConnection(morph.socketPath);
  t.after(() => c.destroy());
  const events = [];
  const waiting = new Map();
  let buf = '';
  let id = 0;
  let ready;
  const authed = new Promise((r) => (ready = r));
  c.on('data', (d) => {
    buf += d;
    for (let nl; (nl = buf.indexOf('\n')) >= 0; buf = buf.slice(nl + 1)) {
      const m = JSON.parse(buf.slice(0, nl));
      if (m['morph.auth']) ready();
      else if ('id' in m) waiting.get(m.id)?.(m);
      else events.push(m);
    }
  });
  await new Promise((r) => c.once('connect', r));
  c.write(`${JSON.stringify({ 'morph.auth': morph.token })}\n`);
  await within('auth', authed);
  const send = (method, params = {}, sessionId) => within(method, new Promise((r) => {
    waiting.set(++id, r);
    c.write(`${JSON.stringify({ id, method, params, sessionId })}\n`);
  }));
  const attached = () => events.filter((e) => e.method === 'Target.attachedToTarget' && e.params.targetInfo.type === 'page').map((e) => e.params);
  return { send, events, attached, end: () => c.destroy() };
}
