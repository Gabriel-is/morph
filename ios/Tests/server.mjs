// The Mac tests' fixtures for the simulator, and the witness of what arrived.
// The app's tests send every request here as a proxy, so pages can use the
// trackers' real addresses and nothing leaves the machine.
//   node server.mjs    prints its port
import { createServer as http } from 'node:http';
import { createServer as https } from 'node:https';
import { connect } from 'node:net';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { extname, join, normalize, sep } from 'node:path';

const FIXTURES = join(import.meta.dirname, '../../tests/fixtures');
const TYPES = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript' };
let requests = [];
let down = false, hang = false;

const dir = mkdtempSync(join(tmpdir(), 'morph-ios-'));
const [k, c] = [join(dir, 'k.pem'), join(dir, 'c.pem')];
execFileSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '30', '-subj', '/CN=morph-test', '-keyout', k, '-out', c], { stdio: 'ignore' });
const tls = { key: readFileSync(k), cert: readFileSync(c) };
rmSync(dir, { recursive: true, force: true });

const note = (req, ws) => {
  const u = new URL(req.url, 'http://x');
  requests.push({ host: (req.headers.host ?? '').split(':')[0], path: u.pathname, query: u.search, ws, method: req.method, cookie: req.headers.cookie ?? '', body: '' });
  const r = requests.at(-1);
  req.on('data', (d) => (r.body += d));
  return u;
};
const site = https(tls, (req, res) => {
  const u = note(req, false);
  const html = (body) => res.writeHead(200, { 'content-type': TYPES['.html'] }).end(body);
  if (u.pathname === '/__redirect') return res.writeHead(302, { location: u.searchParams.get('to') }).end();
  if (u.pathname === '/__resend') return res.writeHead(307, { location: u.searchParams.get('to') }).end();
  if (u.pathname === '/page') return html(`<!doctype html><title>${u.searchParams.get('t')}</title><h1>${u.searchParams.get('t')}</h1>`);
  // Writes down its own colour and sidebar while it's read, then frame by frame.
  if (u.pathname === '/flash') return html('<!doctype html><title>flash</title><style>body{background:rgb(255,255,255)}</style><body><h1>Original</h1><aside>Side</aside><script>window.seen=[];const look=()=>seen.push([getComputedStyle(document.body).backgroundColor,document.querySelector("aside").checkVisibility()].join());look();let n=0;const f=()=>{look();if(++n<10)requestAnimationFrame(f)};requestAnimationFrame(f)</script>');
  // A page as tall as a long article, and a shop's order form.
  if (u.pathname === '/tall') return html(`<!doctype html><title>${u.searchParams.get('t')}</title><div style="height: 9000px">tall</div>`);
  if (u.pathname === '/form') return html('<!doctype html><title>Form</title><form method="post" action="/order"><input name="what" value="one"></form>');
  if (u.pathname === '/order' || u.pathname === '/cart') return html(`<!doctype html><title>${u.pathname}</title><form method="post" action="/order"><input name="pay" value="now"></form>`);
  if (u.pathname === '/cookie') return res.writeHead(200, { 'content-type': TYPES['.html'], 'set-cookie': 'strict=1; SameSite=Strict; Secure; Path=/' }).end('<!doctype html><title>Cookie</title>');
  // Answers once, and then never again.
  if (u.pathname === '/once') return requests.filter((r) => r.path === '/once').length > 1 ? undefined : html('<!doctype html><title>Once</title>');
  if (hang && req.method === 'POST') return;
  // Steps of a checkout that all have the same address.
  if (u.pathname === '/step') return void req.on('end', () => html(`<!doctype html><title>${requests.findLast((r) => r.path === '/step' && r.method === req.method).body || 'start'}</title><form method="post" action="/step"><input name="n"></form>`));
  // Says it's coming, and takes its time.
  if (u.pathname === '/drip') { res.writeHead(200, { 'content-type': TYPES['.html'] }); res.flushHeaders(); return void setTimeout(() => res.end(`<!doctype html><title>Drip</title>${' '.repeat(4096)}`), 300); }
  if (u.pathname === '/empty') return res.writeHead(204).end();
  // Allowed to do nothing at all.
  if (u.pathname === '/strict') return res.writeHead(200, { 'content-type': TYPES['.html'], 'content-security-policy': 'sandbox' }).end('<!doctype html><title>Strict</title>');
  if (u.pathname === '/never') return; // no answer at all
  const file = join(FIXTURES, normalize(u.pathname));
  if (!file.startsWith(FIXTURES + sep) || !existsSync(file) || !extname(file)) return res.writeHead(404).end();
  let body = readFileSync(file);
  // iPhone apps that aren't approved browsers have no service workers; the
  // fixture would stop at that line.
  if (u.pathname.endsWith('reject-all.html')) body = String(body).replace('navigator.serviceWorker.register', 'navigator.serviceWorker?.register');
  res.writeHead(200, { 'content-type': TYPES[extname(file)] ?? 'application/octet-stream' }).end(body);
});
site.on('upgrade', (req, s) => { note(req, true); s.on('error', () => {}); s.end(); });
site.on('tlsClientError', () => {});
site.listen(0, '127.0.0.1');

const proxy = http((req, res) => {
  if (req.url === '/__log') return res.end(JSON.stringify(requests));
  if (req.url === '/__clear') { requests = []; down = hang = false; return res.end(); }
  if (req.url === '/__hang') { hang = !hang; return res.end(); } // forms get no answer
  if (req.url === '/__down') { down = true; return res.end(); }
  res.writeHead(404).end();
});
proxy.on('connect', (req, s, head) => {
  s.on('error', () => {});
  if (down || req.url.startsWith('nowhere.test')) return s.destroy();
  const to = connect(site.address().port, '127.0.0.1', () => { s.write('HTTP/1.1 200 OK\r\n\r\n'); to.write(head); s.pipe(to).pipe(s); });
  for (const x of [s, to]) x.on('error', () => { s.destroy(); to.destroy(); });
});
proxy.listen(0, '127.0.0.1', () => console.log(proxy.address().port));
