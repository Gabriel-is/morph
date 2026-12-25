// The Mac tests' fixtures for the simulator, and the witness of what arrived.
// The app's tests send every request here as a proxy, so pages can use the
// trackers' real addresses and nothing leaves the machine.
//   node Tests/server.mjs [port]
import { createServer as http } from 'node:http';
import { createServer as https } from 'node:https';
import { connect } from 'node:net';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { extname, join, normalize } from 'node:path';

const PORT = Number(process.argv[2] ?? 47391);
const FIXTURES = join(import.meta.dirname, '../../../tests/fixtures');
const TYPES = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript' };
let requests = [];

const dir = mkdtempSync(join(tmpdir(), 'morph-ios-'));
const [k, c] = [join(dir, 'k.pem'), join(dir, 'c.pem')];
execFileSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '30', '-subj', '/CN=morph-test', '-addext', 'subjectAltName=DNS:news.morph.test', '-keyout', k, '-out', c], { stdio: 'ignore' });
const tls = { key: readFileSync(k), cert: readFileSync(c) };
rmSync(dir, { recursive: true, force: true });

const note = (req, ws) => {
  const u = new URL(req.url, 'http://x');
  requests.push({ host: (req.headers.host ?? '').split(':')[0], path: u.pathname, query: u.search, ws, gpc: req.headers['sec-gpc'] ?? null });
  return u;
};
const site = https(tls, (req, res) => {
  const u = note(req, false);
  if (u.pathname === '/__redirect') return res.writeHead(302, { location: u.searchParams.get('to') }).end();
  const html = (body) => res.writeHead(200, { 'content-type': TYPES['.html'] }).end(body);
  if (u.pathname === '/page') return html(`<!doctype html><title>${u.searchParams.get('t')}</title><body style="background:#fff"><h1>${u.searchParams.get('t')}</h1><div style="height:5000px"></div>`);
  // What the page itself sees of its colour, from its first script to its first frames.
  if (u.pathname === '/flash') return html('<!doctype html><title>flash</title><style>body{background:rgb(255,255,255)}</style><body><h1>Original</h1><aside>Side</aside><script>window.seen=[];const look=()=>seen.push([getComputedStyle(document.body).backgroundColor,document.querySelector("aside").checkVisibility()].join());look();let n=0;const f=()=>{look();if(++n<10)requestAnimationFrame(f)};requestAnimationFrame(f)</script>');
  const file = join(FIXTURES, normalize(u.pathname));
  if (!file.startsWith(FIXTURES) || !existsSync(file) || !extname(file)) return res.writeHead(404).end();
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
  if (req.url === '/__clear') { requests = []; return res.end(); }
  res.writeHead(404).end();
});
proxy.on('connect', (req, s, head) => {
  const to = connect(site.address().port, '127.0.0.1', () => { s.write('HTTP/1.1 200 OK\r\n\r\n'); to.write(head); s.pipe(to).pipe(s); });
  for (const x of [s, to]) x.on('error', () => { s.destroy(); to.destroy(); });
});
proxy.listen(PORT, '127.0.0.1', () => console.log(`listening on ${PORT}`));
