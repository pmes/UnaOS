// AETHERAUDITORACLECHECK (SR1285) scratch: the audit helpers ported once onto Playwright + headless Chromium.
// NO non-loopback request: the browser runs with a fail-closed host resolver, every request is routed through
// `gate` (non-allowed schemes/hosts are aborted and recorded), and every request URL is logged for the proof.
'use strict';
const fs = require('fs');
const path = require('path');
const http = require('http');
const net = require('net');
const zlib = require('zlib');
const { chromium } = require('playwright');

const PAGES = path.join(process.env.ORACLE_PAGES || require('os').tmpdir(), 'aether-audit-oracle-pages');
process.on('unhandledRejection', (x) => { if (REC) REC.errors.push('unhandled: ' + String(x && x.message || x).split('\n')[0]); });
fs.mkdirSync(PAGES, { recursive: true });

// ---------- Rust-ish value helpers (prototypes in this Node process only) ----------
class Opt {
  constructor(some, v) { this.some = some; this.v = v; }
  unwrap_() { if (!this.some) throw new Error('unwrap on None'); return this.v; }
  unwrap_or_(d) { return this.some ? this.v : d; }
  unwrap_or_default_() { return this.some ? this.v : ''; }
  is_some_() { return this.some; } is_none_() { return !this.some; }
  is_some_and_(f) { return this.some && f(this.v); }
  map_(f) { return this.some ? Some(f(this.v)) : None; }
  map_or_(d, f) { return this.some ? f(this.v) : d; }
  clone_() { return this; } to_string_() { return this; } ok_() { return this; }
  zip_(o) { return this.some && o.some ? Some([this.v, o.v]) : None; }
  contains_(x) { return this.some && eq(this.v, x); }
  toJSON() { return this.some ? { Some: this.v } : 'None'; }
}
const Some = (v) => new Opt(true, v);
const None = new Opt(false, undefined);
const def = (proto, name, f) => Object.defineProperty(proto, name, { value: f, configurable: true, writable: true });
for (const [n, f] of Object.entries({
  round_() { return Math.sign(this) * Math.round(Math.abs(this)); }, abs_() { return Math.abs(this); }, floor_() { return Math.floor(this); },
  ceil_() { return Math.ceil(this); }, max_(b) { return Math.max(this, b); }, min_(b) { return Math.min(this, b); }, powi_(k) { return Math.pow(this, k); },
  sqrt_() { return Math.sqrt(this); }, signum_() { return Math.sign(this); }, to_string_() { return String(this); }, clone_() { return +this; },
  unwrap_() { return +this; }, saturating_sub_(b) { return Math.max(0, this - b); }, is_nan() { return Number.isNaN(+this); },
})) def(Number.prototype, n, f);
for (const [n, f] of Object.entries({
  contains_(s) { return typeof s === 'function' ? Array.from(this).some(s) : this.includes(s); }, len_() { return Buffer.byteLength(String(this)); },
  to_string_() { return String(this); }, clone_() { return String(this); }, unwrap_() { return String(this); },
  split_(s) { return String(this).split(s); }, lines_() { return String(this).split('\n'); }, trim_() { return String(this).trim(); },
  trim_end_() { return String(this).trimEnd(); }, trim_start_() { return String(this).trimStart(); },
  starts_with_(s) { return this.startsWith(s); }, ends_with_(s) { return this.endsWith(s); }, is_empty_() { return this.length === 0; },
  chars_() { return Array.from(String(this)); }, matches_count_(p) { return String(this).split(p).slice(1); },
  split_whitespace_() { return String(this).split(/\s+/).filter((x) => x); }, to_lowercase_() { return this.toLowerCase(); },
  to_uppercase_() { return this.toUpperCase(); }, parse_() { const v = Number(this); return Number.isNaN(v) ? None : Some(v); },
  unwrap_or_default_() { return String(this); }, iter_() { return Array.from(String(this)); },
})) def(String.prototype, n, f);
def(Boolean.prototype, 'unwrap_', function () { return this.valueOf(); });
for (const [n, f] of Object.entries({
  iter_() { return this; }, collect_() { return this; }, count_() { return this.length; }, all_(f) { return this.every(f); }, any_(f) { return this.some(f); },
  last_() { return this.length ? Some(this[this.length - 1]) : None; }, first_() { return this.length ? Some(this[0]) : None; },
  to_string_() { return this; }, clone_() { return this.slice(); }, unwrap_() { return this; }, len_() { return this.length; }, is_empty_() { return this.length === 0; },
  min_() { return this.length ? Some(this.reduce((a, b) => (b < a ? b : a))) : None; }, max_() { return this.length ? Some(this.reduce((a, b) => (b > a ? b : a))) : None; },
  find_(f) { const i = this.findIndex(f); return i < 0 ? None : Some(this[i]); }, position_(f) { const i = this.findIndex(f); return i < 0 ? None : Some(i); },
  sum_() { return this.reduce((a, b) => a + b, 0); }, join_(s) { return this.join(s); }, map_(f) { return this.map((x) => f(x)); }, filter_(f) { return this.filter((x) => f(x)); },
  filter_map_(f) { return this.map((x) => f(x)).filter((o) => o.some).map((o) => o.v); },
  flat_map_(f) { return this.flatMap((x) => { const r = f(x); return r instanceof Opt ? (r.some ? [r.v] : []) : r; }); },
  contains_(x) { return this.some((y) => eq(x, y)); }, get_(i) { return i < this.length ? Some(this[i]) : None; }, rev_() { return this.slice().reverse(); },
  enumerate_() { return this.map((x, i) => [i, x]); }, zip_(o) { return this.slice(0, Math.min(this.length, o.length)).map((x, i) => [x, o[i]]); },
  windows_(k) { const r = []; for (let i = 0; i + k <= this.length; i++) r.push(this.slice(i, i + k)); return r; },
  chunks_(k) { const r = []; for (let i = 0; i < this.length; i += k) r.push(this.slice(i, i + k)); return r; },
  skip_(k) { return this.slice(k); }, take_(k) { return this.slice(0, k); }, nth_(k) { return k < this.length ? Some(this[k]) : None; },
  at_(i) { return this[i]; }, push_(x) { this.push(x); }, sort_() { this.sort((a, b) => (a < b ? -1 : a > b ? 1 : 0)); }, dedup_() { const r = this.filter((x, i) => i === 0 || !eq(x, this[i - 1])); this.length = 0; this.push(...r); },
})) def(Array.prototype, n, f);
def(String.prototype, 'at_', function (i) { return this[i]; });
def(String.prototype, 'join_', function () { return String(this); });

function eq(a, b) {
  if (a instanceof Opt || b instanceof Opt) return a instanceof Opt && b instanceof Opt && a.some === b.some && (!a.some || eq(a.v, b.v));
  if (Array.isArray(a) && Array.isArray(b)) return a.length === b.length && a.every((x, i) => eq(x, b[i]));
  return a === b || (typeof a === 'number' && typeof b === 'number' && a === b);
}
const ne = (a, b) => !eq(a, b);
const range = (a, b, incl) => {
  const r = [];
  if (Number.isInteger(a) && Number.isInteger(b) && b - a < 1e6) for (let i = a; incl ? i <= b : i < b; i++) r.push(i);
  Object.defineProperty(r, 'contains_', { value: (x) => (incl ? a <= x && x <= b : a <= x && x < b) });
  return r;
};
const asint = (x) => Math.trunc(x);
const disp = (x) => (x instanceof Opt ? JSON.stringify(x) : Array.isArray(x) ? JSON.stringify(x) : String(x));
const dbg = (x) => (typeof x === 'string' ? JSON.stringify(x) : JSON.stringify(x));
const fix = (x, k) => Number(x).toFixed(k);
const string_new = () => '';
const vec_new = () => [];
const f64_max = (a, b) => Math.max(a, b);
const ms = (n) => n; const secs = (n) => n * 1000;
const instant_now = () => ({ t: Date.now(), elapsed_() { return { ms: Date.now() - this.t }; } });
const panic = (m) => { throw new Error('panic: ' + m); };
const sleep = (n) => new Promise((r) => setTimeout(r, n));
const matches_ = (v, pat) => { throw new Error('matches! unported: ' + pat); };
const test_root_new = () => ({});
const Ev = (name) => (...args) => ({ ev: name, args });

// ---------- recording ----------
let REC = null;
const val = (x) => (x instanceof Opt ? x.toJSON() : x);
// async-aware iterator adaptors: a closure that awaits a helper returns a promise; resolve them all, then go on
const ASYNC_ADAPT = {
  map_: (a, rs) => rs, filter_: (a, rs) => a.filter((_, i) => rs[i]), all_: (a, rs) => rs.every(Boolean), any_: (a, rs) => rs.some(Boolean),
  find_: (a, rs) => { const i = rs.findIndex(Boolean); return i < 0 ? None : Some(a[i]); }, position_: (a, rs) => { const i = rs.findIndex(Boolean); return i < 0 ? None : Some(i); },
  flat_map_: (a, rs) => rs.flatMap((r) => (r instanceof Opt ? (r.some ? [r.v] : []) : r)), filter_map_: (a, rs) => rs.filter((o) => o.some).map((o) => o.v),
};
for (const [n, k] of Object.entries(ASYNC_ADAPT)) {
  const sync = Array.prototype[n];
  def(Array.prototype, n, function (f) {
    if (!this.length) return k(this, []);
    const r0 = f(this[0]);
    if (r0 && typeof r0.then === 'function') {
      // sequential, like the Rust loop (a click must not race the next probe)
      return (async () => { const rs = [await r0]; for (let i = 1; i < this.length; i++) rs.push(await f(this[i])); return k(this, rs); })();
    }
    const rs = [r0]; for (let i = 1; i < this.length; i++) rs.push(f(this[i]));
    return n === 'contains_' ? sync.call(this, f) : k(this, rs);
  });
}
for (const n of new Set([...Object.getOwnPropertyNames(Array.prototype), ...Object.getOwnPropertyNames(Number.prototype), ...Object.getOwnPropertyNames(String.prototype)].filter((n) => n.endsWith('_')))) {
  def(Promise.prototype, n, function (...a) { return this.then((v) => v[n](...a)); });
}
async function rec_assert_eq(l, r, msg, raw) { l = await l; r = await r; REC.asserts.push({ k: 'eq', left: val(l), right: val(r), pass: eq(l, r), msg, raw }); }
async function rec_assert_ne(l, r, msg, raw) { l = await l; r = await r; REC.asserts.push({ k: 'ne', left: val(l), right: val(r), pass: !eq(l, r), msg, raw }); }
async function rec_assert(c, msg, raw, expr) { c = await c; REC.asserts.push({ k: 'assert', pass: !!c, msg, raw, expr }); }

// ---------- loopback server (the audit_js_server routes + the page) ----------
let SERVER = null, PORT = 0, DEAD = 0, CUR_HTML = '';
async function startServer() {
  SERVER = http.createServer((req, res) => {
    const p = req.url.split('?')[0];
    const send = (status, ty, body) => { res.writeHead(status, { 'Content-Type': ty, 'Access-Control-Allow-Origin': '*', 'Content-Length': Buffer.byteLength(body), Connection: 'close' }); res.end(body); };
    if (p === '/' || p === '/page') return send(200, 'text/html; charset=utf-8', CUR_HTML);
    if (p === '/data.json') return send(200, 'application/json', '{"n":7}');
    if (p === '/mod.js') return send(200, 'text/javascript', 'export const v = 42; export const u = import.meta.url;');
    if (p === '/text') return send(200, 'text/plain', 'hello');
    if (p === '/slow') return setTimeout(() => send(200, 'text/plain', 'hello'), 3000);
    send(404, 'text/plain', '');
  });
  await new Promise((r) => SERVER.listen(0, '127.0.0.1', r));
  PORT = SERVER.address().port;
  const s = net.createServer(); await new Promise((r) => s.listen(0, '127.0.0.1', r)); DEAD = s.address().port; await new Promise((r) => s.close(r));
}

// ---------- the audit_api_server port (SR1276 routes; raw TCP so the headers match byte for byte) ----------
const crypto = require('crypto');
let API = 0, API2 = 0;
function apiServer() {
  const srv = net.createServer((c) => {
    c.setTimeout(5000, () => c.destroy());
    let buf = Buffer.alloc(0), done = false;
    c.on('error', () => {});
    c.on('data', (d) => {
      if (done) return;
      buf = Buffer.concat([buf, d]);
      const he = buf.indexOf('\r\n\r\n'); if (he < 0) return;
      const head = buf.subarray(0, he).toString('latin1').split('\r\n');
      const [method = 'GET', pth = '/'] = head[0].split(' ');
      const hs = {}; for (const l of head.slice(1)) { const k = l.indexOf(':'); if (k > 0) { const n = l.slice(0, k).trim().toLowerCase(); if (!(n in hs)) hs[n] = l.slice(k + 1).trim(); } }
      const clen = parseInt(hs['content-length'] || '0', 10) || 0;
      if (buf.length < he + 4 + clen) return;
      done = true;
      const body = buf.subarray(he + 4, he + 4 + clen);
      const rest = buf.subarray(he + 4 + clen);
      const w = (x) => { try { c.write(x); } catch (_) {} };
      if (method === 'OPTIONS') { const allow = pth === '/nopre' ? '' : 'Access-Control-Allow-Headers: x-test, content-type\r\n'; w(`HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, PUT\r\n${allow}Content-Length: 0\r\nConnection: close\r\n\r\n`); return c.end(); }
      if (pth === '/ws') {
        const key = crypto.createHash('sha1').update((hs['sec-websocket-key'] || '') + '258EAFA5-E914-47DA-95CA-C5AB0DC85B11').digest('base64');
        w(`HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ${key}\r\n\r\n`);
        c.setTimeout(0);
        let wb = rest; c.removeAllListeners('data');
        const pump = () => {
          for (;;) {
            if (wb.length < 2) return; const op = wb[0] & 15; let len = wb[1] & 127, o = 2;
            if (len === 126) { if (wb.length < 4) return; len = wb.readUInt16BE(2); o = 4; } else if (len === 127) { if (wb.length < 10) return; len = Number(wb.readBigUInt64BE(2)); o = 10; }
            const masked = wb[1] & 128; const mk = masked ? wb.subarray(o, o + 4) : null; if (masked) o += 4;
            if (wb.length < o + len) return;
            const pl = Buffer.from(wb.subarray(o, o + len)); if (masked) for (let i = 0; i < pl.length; i++) pl[i] ^= mk[i % 4];
            wb = wb.subarray(o + len);
            if (op === 0xA) continue;
            const hd = pl.length < 126 ? Buffer.from([0x80 | (op === 9 ? 0xA : op), pl.length]) : Buffer.from([0x80 | (op === 9 ? 0xA : op), 126, pl.length >> 8, pl.length & 255]);
            w(Buffer.concat([hd, pl])); if (op === 8) return c.end();
          }
        };
        c.on('data', (d) => { wb = Buffer.concat([wb, d]); pump(); }); pump();
        return;
      }
      if (pth === '/stream') { w('HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: 9\r\nConnection: close\r\n\r\n'); let k = 0; const t = () => { if (k < 3) { w(['aaa', 'bbb', 'ccc'][k++]); setTimeout(t, 40); } else c.end(); }; return t(); }
      if (pth === '/sse') { w('HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\ndata: hi\n\n'); return setTimeout(() => c.end(), 2000); }
      const reply = () => {
        const echo = JSON.stringify({ body: body.toString('utf8'), cookie: hs['cookie'] || '', ct: hs['content-type'] || '', h: hs['x-test'] || '', m: method });
        const R = { '/echo': ['200 OK', 'application/json', 'X-Reply: r1\r\n', echo], '/nopre': ['200 OK', 'application/json', 'X-Reply: r1\r\n', echo], '/redir': ['302 Found', 'text/plain', 'Location: /echo\r\n', ''], '/teapot': ["418 I'm a teapot", 'text/plain', '', 'tea'],
          '/setcookie': ['200 OK', 'text/plain', 'Set-Cookie: auditapi_ho=1; HttpOnly; Path=/\r\nSet-Cookie: auditapi_vis=2; Path=/\r\n', 'set'], '/noacao': ['200 OK', 'text/plain', '', 'secret'], '/page.html': ['200 OK', 'text/html', '', '<!doctype html><p id="x">doc</p>'],
          '/lib.js': ['200 OK', 'text/javascript', '', 'self.libv = 5;'], '/data.json': ['200 OK', 'application/json', '', '{"n":7}'], '/text': ['200 OK', 'text/plain', '', 'hello'], '/slow': ['200 OK', 'text/plain', '', 'hello'],
          '/page': ['200 OK', 'text/html; charset=utf-8', '', CUR_HTML] };
        const [st, ty, ex, bd] = R[pth] || ['404 Not Found', 'text/plain', '', ''];
        const acao = pth === '/noacao' ? '' : 'Access-Control-Allow-Origin: *\r\n';
        w(`HTTP/1.1 ${st}\r\nContent-Type: ${ty}\r\n${acao}${ex}Content-Length: ${Buffer.byteLength(bd)}\r\nConnection: close\r\n\r\n${bd}`); c.end();
      };
      if (pth === '/slow') setTimeout(reply, 3000); else reply();
    });
  });
  return new Promise((r) => srv.listen(0, '127.0.0.1', () => r(srv.address().port)));
}

// ---------- fonts (AETHERFONTHERMETIC, SR1303) ----------
// Chromium measures with the SAME faces and generic map as the aether lib-test build: `TEST_GENERICS` is read from
// handlers/aether/src/fonts/mod.rs (written once there), a fonts.conf naming only the tree's fonts/ and one alias per
// row is written to the pages dir and handed to the browser as FONTCONFIG_FILE, and every page gets
// Page.setFontFamilies (standard / serif / sansSerif / fixed / cursive / fantasy = each row's first candidate).
// ORACLE_SYSTEM_FONTS=1 keeps the machine's fontconfig (the pre-SR1303 setting).
const REPO = path.resolve(__dirname, '../../../../..');
function readGenerics() {
  const src = fs.readFileSync(path.join(REPO, 'handlers/aether/src/fonts/mod.rs'), 'utf8');
  const m = src.match(/const TEST_GENERICS: db::Generics = &\[([\s\S]*?)\n\];/);
  if (!m) throw new Error('TEST_GENERICS not found in fonts/mod.rs');
  const rows = [...m[1].matchAll(/\("([^"]+)", &\[([^\]]*)\]\)/g)].map((r) => [r[1], [...r[2].matchAll(/"([^"]+)"/g)].map((c) => c[1])]);
  return new Map(rows);
}
const esc = (x) => x.replace(/&/g, '&amp;').replace(/</g, '&lt;');
const FONTS = process.env.ORACLE_SYSTEM_FONTS ? null : (() => {
  const g = readGenerics();
  const first = (k) => { const c = g.get(k); if (!c || !c.length) throw new Error('no generic row ' + k); return c[0]; };
  const conf = path.join(PAGES, 'fonts.conf');
  const aliases = [...g].map(([k, c]) => `  <alias><family>${esc(k)}</family><prefer>${c.map((f) => `<family>${esc(f)}</family>`).join('')}</prefer></alias>`).join('\n');
  fs.writeFileSync(conf, `<?xml version="1.0"?>\n<!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">\n<fontconfig>\n  <dir>${esc(path.join(REPO, 'fonts'))}</dir>\n  <cachedir>${esc(path.join(PAGES, 'fccache'))}</cachedir>\n${aliases}\n  <!-- text_host hint_mode's default hintstyle 1 (slight) -->\n  <match target="pattern"><edit name="hintstyle" mode="assign"><const>hintslight</const></edit></match>\n</fontconfig>\n`);
  return { conf, families: { standard: first('serif'), serif: first('serif'), sansSerif: first('sans-serif'), fixed: first('monospace'), cursive: first('cursive'), fantasy: first('fantasy') } };
})();
function fontEnv() { const env = { ...process.env }; if (FONTS) env.FONTCONFIG_FILE = FONTS.conf; return env; }

// ---------- browser ----------
let BROWSER = null, PAGE_N = 0;
const ALLOWED = (u) => /^(about:|data:|file:|blob:|chrome-error:)/.test(u) || u.startsWith('http://127.0.0.1:') || u.startsWith('ws://127.0.0.1:');
async function launch() {
  await startServer();
  API = await apiServer(); API2 = await apiServer();
  BROWSER = await chromium.launch({ env: fontEnv(), args: ['--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1, EXCLUDE localhost', '--disable-background-networking', '--disable-component-update', '--no-pings'] });
  return BROWSER;
}

class Engine {
  constructor(ctx, page, w, h, normalize) {
    this.ctx = ctx; this.page = page; this.width = w; this.height = h; this.normalize = normalize;
    this.gen = 0; this.shot = null; this.shotGen = -1; this.navs = []; this.loaded = false; this.scroll_x = 0; this.scroll_y = 0;
  }
  norm(s) { return this.normalize && typeof s === 'string' ? s.replaceAll(`http://127.0.0.1:${PORT}`, 'https://example.com') : s; }
  async frame() { this.gen++; await cev(this, 'new Promise((r) => requestAnimationFrame(() => setTimeout(r, 0)))', true).catch(() => {}); }
  async render_frame() { await this.frame(); }
  async tick() { await this.frame(); }
  async eval_string(src) { return js_page_eval(this, src); }
  async eval_number(src) { return js_num(this, src); }
  async handle_event(ev) {
    this.gen++;
    const [a, b] = ev.args; const m = this.page.mouse;
    if (ev.ev === 'Text') await this.page.keyboard.type(String(a));
    else if (ev.ev === 'MouseDown') { await m.move(a, b); await m.down(); }
    else if (ev.ev === 'MouseUp') { await m.move(a, b); await m.up(); }
    else if (ev.ev === 'MouseMove') await m.move(a, b);
    else if (ev.ev === 'KeyDown') await this.page.keyboard.press(String(a));
    else if (ev.ev === 'Resize') { await this.page.setViewportSize({ width: a, height: b }); this.width = a; this.height = b; }
    else throw new Error('event ' + ev.ev);
  }
  async take_pending_nav() {
    await sleep(250);
    const n = this.navs.shift();
    if (!n) return None;
    return Some({ method: n.method, url: this.norm(n.url), content_type: n.ct ? Some(n.ct) : None, body: n.body != null ? Some(n.body) : None });
  }
  surface() { throw new Error('surface unported'); }
}

// every page evaluation goes through CDP Runtime.evaluate with userGesture:false (Playwright's evaluate grants
// transient user activation, which the engine's script evaluation never has); only real mouse/key input activates.
async function cev(e, expr, awaitPromise = false) {
  const r = await e.cdp.send('Runtime.evaluate', { expression: expr, returnByValue: true, awaitPromise, userGesture: false });
  if (r.exceptionDetails) throw new Error((r.exceptionDetails.exception && r.exceptionDetails.exception.description) || r.exceptionDetails.text);
  return r.result.value;
}
const NOROUTE = !!process.env.ORACLE_NOROUTE;
async function newEngine(w, h, normalize) {
  const ctx = await BROWSER.newContext({ viewport: { width: w, height: h }, deviceScaleFactor: 1, permissions: ['clipboard-read', 'clipboard-write'] });
  const page = await ctx.newPage();
  const e = new Engine(ctx, page, w, h, normalize);
  e.cdp = await ctx.newCDPSession(page);
  if (FONTS) await e.cdp.send('Page.setFontFamilies', { fontFamilies: FONTS.families }); // AETHERFONTHERMETIC (SR1303)
  ctx.on('request', (r) => {
    REC.requests.push(r.url());
    if (NOROUTE && r.isNavigationRequest() && e.loaded) {
      let mainNav = false; try { mainNav = r.frame() === r.frame().page().mainFrame(); } catch (_) { mainNav = true; }
      if (mainNav) e.navs.push({ method: r.method()[0] + r.method().slice(1).toLowerCase(), url: r.url(), ct: r.method() === 'GET' ? null : (r.headers()['content-type'] || null), body: r.method() === 'GET' ? null : r.postData() });
      if (!ALLOWED(r.url())) REC.blocked.push(r.url() + ' (resolver)');
    }
  });
  ctx.on('page', (p) => { if (p !== page) REC.popups++; });
  if (!NOROUTE) await ctx.route('**/*', async (route) => {
    const r = route.request(); const u = r.url();
    let mainNav = false;
    if (r.isNavigationRequest() && e.loaded) { try { mainNav = r.frame() === r.frame().page().mainFrame(); } catch (_) { mainNav = true; /* a popup's first navigation: no frame yet */ } }
    if (!ALLOWED(u) && !mainNav) { REC.blocked.push(u); return route.abort('blockedbyclient'); }
    if (mainNav) {
      if (!ALLOWED(u)) REC.blocked.push(u);
      e.navs.push({ method: r.method()[0] + r.method().slice(1).toLowerCase(), url: u, ct: r.method() === 'GET' ? null : (r.headers()['content-type'] || null), body: r.method() === 'GET' ? null : r.postData() });
      return route.abort('aborted');
    }
    return route.continue();
  });
  REC.engines.push(e);
  return e;
}

async function sel_engine(html) {
  const e = await newEngine(400, 200, false);
  const f = path.join(PAGES, `sel-${process.pid}-${++PAGE_N}.html`);
  fs.writeFileSync(f, html);
  await e.page.goto('file://' + f, { waitUntil: 'load' });
  e.loaded = true;
  await e.frame();
  return e;
}

async function live_loop_engine(head, body, setup) {
  const html = `<!doctype html><html id="h"><head><script>window.log = []; function L(x) { log.push(x); document.documentElement.setAttribute('data-log', log.join(',')); }</script>${head}</head><body style="margin:0">${body}</body></html>`;
  const e = await newEngine(400, 300, true);
  CUR_HTML = html;
  await e.page.goto(`http://127.0.0.1:${PORT}/`, { waitUntil: 'load' });
  e.loaded = true;
  await e.frame();
  await cev(e, `(0, eval)(${JSON.stringify(setup + "; ''")})`).catch((x) => REC.errors.push('setup: ' + x.message.split('\n')[0]));
  return e;
}

async function fontface_net_engine(port, body) {
  const html = `<!doctype html><html id="h"><head><script>window.log = []; function L(x) { log.push(x); document.documentElement.setAttribute('data-log', log.join(',')); }</script></head><body style="margin:0">${body}</body></html>`;
  const e = await newEngine(400, 300, false);
  CUR_HTML = html;
  await e.page.goto(`http://127.0.0.1:${PORT}/page`, { waitUntil: 'load' });
  e.loaded = true;
  await e.frame();
  return e;
}

async function js_page_eval(e, src) {
  e.gen++;
  try {
    return e.norm(await cev(e, `String((0, eval)(${JSON.stringify(src)}))`));
  } catch (x) { REC.errors.push('eval: ' + x.message.split('\n')[0]); return 'EVALERR:' + x.message.split('\n')[0]; }
}
async function js_num(e, expr) { return Number(await js_page_eval(e, expr)); }
async function live_loop_log(e) { return e.norm(await cev(e, "document.documentElement.getAttribute('data-log') || ''").catch(() => 'EVALERR')); }
async function live_loop_frames(e, want, max) {
  for (let k = 0; k < max; k++) {
    await e.frame();
    if ((await live_loop_log(e)) === want) break;
  }
  return live_loop_log(e);
}

function decodePng(buf) {
  let p = 8, w = 0, h = 0, ct = 0; const idat = [];
  while (p < buf.length) {
    const len = buf.readUInt32BE(p); const type = buf.toString('ascii', p + 4, p + 8); const d = buf.subarray(p + 8, p + 8 + len);
    if (type === 'IHDR') { w = d.readUInt32BE(0); h = d.readUInt32BE(4); ct = d[9]; if (d[8] !== 8 || d[12] !== 0) throw new Error('png format'); }
    else if (type === 'IDAT') idat.push(d);
    p += 12 + len;
  }
  const bpp = ct === 6 ? 4 : ct === 2 ? 3 : 0; if (!bpp) throw new Error('png colour type ' + ct);
  const raw = zlib.inflateSync(Buffer.concat(idat)); const stride = w * bpp; const out = Buffer.alloc(w * h * 3); const prev = Buffer.alloc(stride); const cur = Buffer.alloc(stride);
  for (let y = 0; y < h; y++) {
    const f = raw[y * (stride + 1)]; const line = raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1));
    for (let x = 0; x < stride; x++) {
      const a = x >= bpp ? cur[x - bpp] : 0, b = prev[x], c = x >= bpp ? prev[x - bpp] : 0;
      let v = line[x];
      if (f === 1) v += a; else if (f === 2) v += b; else if (f === 3) v += (a + b) >> 1;
      else if (f === 4) { const pp = a + b - c, pa = Math.abs(pp - a), pb = Math.abs(pp - b), pc = Math.abs(pp - c); v += pa <= pb && pa <= pc ? a : pb <= pc ? b : c; }
      cur[x] = v & 255;
    }
    for (let x = 0; x < w; x++) { out[(y * w + x) * 3] = cur[x * bpp]; out[(y * w + x) * 3 + 1] = cur[x * bpp + 1]; out[(y * w + x) * 3 + 2] = cur[x * bpp + 2]; }
    cur.copy(prev);
  }
  return { w, h, px: out };
}
async function shot(e) {
  if (e.shot && e.shotGen === e.gen) return e.shot;
  e.shot = decodePng(await e.page.screenshot({ type: 'png', caret: 'initial', animations: 'allow' }));
  e.shotGen = e.gen;
  return e.shot;
}
async function imgalt_px(e, x, y) { const s = await shot(e); const i = (y * s.w + x) * 3; return [s.px[i], s.px[i + 1], s.px[i + 2]]; }
async function imgalt_ink(e, x0, x1, y0, y1) {
  const s = await shot(e); let n = 0;
  for (let y = y0; y < y1; y++) for (let x = x0; x < x1; x++) { if (x >= s.w || y >= s.h) continue; const i = (y * s.w + x) * 3; if (s.px[i] < 128 && s.px[i + 1] < 128 && s.px[i + 2] < 128) n++; }
  return n;
}
async function imgalt_rect(e, id) {
  const r = await cev(e, `(function () { const b = document.getElementById(${JSON.stringify(id)}).getBoundingClientRect(); return [b.left, b.top, b.width, b.height]; })()`).catch((x) => { REC.errors.push('rect ' + id + ': ' + x.message.split('\n')[0]); return [NaN, NaN, NaN, NaN]; });
  e.gen++;
  return r;
}
async function click_id(e, id) {
  const [l, t, w, h] = await imgalt_rect(e, id);
  await e.page.mouse.click(l + w / 2, t + h / 2);
  e.gen++;
}
async function key(e, k) { e.gen++; await e.page.keyboard.press(k); }

// ---------- the audit helpers (engine_tests.rs SR1255 / SR1256 / SR1272 / SR1273), ported by hand ----------
const AUDIT_CSS_RED_SVG = "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' width='100' height='100'><rect width='100' height='100' fill='red'/></svg>";
async function audit_css_engine(css, body) { return sel_engine(`<!doctype html><html><head><style>${css}</style></head><body style="margin:0;font:16px sans-serif">${body}</body></html>`); }
async function audit_css_cs(e, id, prop) { return js_page_eval(e, `getComputedStyle(document.getElementById('${id}')).getPropertyValue('${prop}')`); }
async function audit_css_fit_engine(style) { const e = await audit_css_engine('', `<img id="i" style="display:block;width:200px;height:100px;${style}" src="${AUDIT_CSS_RED_SVG}">`); await e.tick(); await e.render_frame(); return e; }
async function audit_css_stack_px(ctx) {
  const e = await audit_css_engine('.w { position: relative; height: 60px } .ctx { position: relative } .r { position: absolute; top: 0; left: 0; width: 50px; height: 50px; background: rgb(255, 0, 0); z-index: 100 } .g { position: absolute; top: 0; left: 0; width: 50px; height: 50px; background: rgb(0, 255, 0); z-index: 1 }',
    `<div class="w"><div class="ctx" style="${ctx}"><div class="r"></div></div><div class="g"></div></div>`);
  return imgalt_px(e, 25, 25);
}
async function audit_css_media(q) { const e = await audit_css_engine(`#t { color: rgb(255, 0, 0) } @media ${q} { #t { color: rgb(0, 128, 0) } }`, '<div id="t">x</div>'); return audit_css_cs(e, 't', 'color'); }
async function audit_css_supports(c) { const e = await audit_css_engine(`#t { color: rgb(255, 0, 0) } @supports ${c} { #t { color: rgb(0, 128, 0) } }`, '<div id="t">x</div>'); return audit_css_cs(e, 't', 'color'); }
async function audit_css_count(e, id, f) {
  const [l, t, w, h] = await imgalt_rect(e, id);
  const x0 = asint(Math.max(l, 0)), y0 = asint(Math.max(t, 0)), x1 = Math.min(asint(l + w), e.width), y1 = Math.min(asint(t + h), 199);
  let n = 0;
  for (let y = y0; y < y1; y++) for (let x = x0; x < x1; x++) if (f(await imgalt_px(e, x, y))) n++;
  return n;
}
async function audit_css_overlay_hit(style) {
  const e = await audit_css_engine('#base { width: 100px; height: 100px } #o { position: absolute; top: 0; left: 0; width: 100px; height: 100px }', `<div id="base"></div><div id="o" style="${style}"></div>`);
  return js_page_eval(e, 'String(document.elementFromPoint(50, 50).id)');
}
async function audit_css_unit_width(extra, w) { const e = await audit_css_engine(`${extra} #t { width: ${w}; height: 1px }`, '<div id="p"><div id="t"></div></div>'); return (await imgalt_rect(e, 't'))[2]; }
async function audit_js_page(head, body, setup) { return live_loop_engine(head, body, `try { ${setup} } catch (x) { L('throw:' + x) }`); }
async function audit_js_probe(e, expr) { return js_page_eval(e, `(function () { try { return String(${expr}); } catch (x) { return 'throw:' + x; } })()`); }
async function audit_js_net(body, setup) {
  const e = await fontface_net_engine(PORT, body);
  const src = setup.replaceAll('PORT', String(PORT)).replaceAll('DEAD', String(DEAD));
  await js_page_eval(e, `try { ${src} } catch (x) { L('throw:' + x) }; ''`);
  return e;
}
async function audit_api_net(body, setup) {
  const html = `<!doctype html><html id="h"><head><script>window.log = []; function L(x) { log.push(x); document.documentElement.setAttribute('data-log', log.join(',')); }</script></head><body style="margin:0">${body}</body></html>`;
  const e = await newEngine(400, 300, false);
  CUR_HTML = html;
  await e.page.goto(`http://127.0.0.1:${API}/page`, { waitUntil: 'load' });
  e.loaded = true;
  await e.frame();
  const src = setup.replaceAll('PORT2', String(API2)).replaceAll('PORT', String(API)).replaceAll('DEAD', String(DEAD));
  await js_page_eval(e, `try { ${src} } catch (x) { L('throw:' + x) }; ''`);
  return e;
}
async function audit_api_frames(e, want) {
  for (let k = 0; k < 400; k++) { if ((await live_loop_frames(e, want, 1)) === want) break; await sleep(10); }
  return live_loop_log(e);
}
async function audit_forms_type(e, id, s) { await click_id(e, id); await e.handle_event(Ev('Text')(s)); }
async function audit_forms_nav(e) {
  const o = await e.take_pending_nav();
  if (!o.some) return 'none';
  const od = o.v;
  return `${od.method} ${od.url} ${od.content_type.unwrap_or_('-')} ${od.body.unwrap_or_('-')}`;
}
async function audit_forms_focus_walk(e, keys) {
  const out = [];
  for (const k of keys) { await key(e, k); out.push(await audit_js_probe(e, 'document.activeElement && document.activeElement.id')); }
  return out.join(',');
}
async function audit_text_rect(css, body, id) { const e = await audit_css_engine(css, body); return imgalt_rect(e, id); }
async function audit_text_ink_x(e, x0, x1, y0, y1) {
  const cols = []; for (let x = x0; x < x1; x++) if ((await imgalt_ink(e, x, x + 1, y0, y1)) > 0) cols.push(x);
  return cols.length ? Some([cols[0], cols[cols.length - 1]]) : None;
}
async function deco_per_line_rows(e, id, hue) {
  const [l, t, w, h] = await imgalt_rect(e, id);
  const sw = e.width, sh = e.height;
  const x0 = asint(Math.max(Math.floor(l), 0)), x1 = Math.min(asint(Math.ceil(l + w)), sw);
  const y0 = asint(Math.max(Math.floor(t), 0)), y1 = Math.min(asint(Math.ceil(t + h)) + 8, sh);
  const rows = []; let n = 0;
  for (let y = y0; y < y1; y++) { let k = 0; for (let x = x0; x < x1; x++) if (hue(await imgalt_px(e, x, y))) k++; if (k > 0) { rows.push(y - Math.floor(t)); n += k; } }
  return [rows, n];
}

module.exports = {
  launch, FONTS, fontEnv, get PORT() { return PORT; }, setRec: (r) => { REC = r; }, getRec: () => REC, closeAll: async () => { for (const e of REC.engines) await e.ctx.close().catch(() => {}); },
  scope: {
    Opt, Some, None, eq, ne, range, asint, disp, dbg, fix, string_new, vec_new, f64_max, ms, secs, instant_now, panic, sleep, matches_, Ev, test_root_new,
    rec_assert_eq, rec_assert_ne, rec_assert, sel_engine, live_loop_engine, fontface_net_engine, js_page_eval, js_num, live_loop_log, live_loop_frames,
    imgalt_px, imgalt_ink, imgalt_rect, click_id, key, audit_css_engine, audit_css_cs, audit_css_fit_engine, audit_css_stack_px, audit_css_media,
    audit_css_supports, audit_css_count, audit_css_overlay_hit, audit_css_unit_width, audit_js_page, audit_js_probe, audit_js_net, audit_forms_type,
    audit_forms_nav, audit_forms_focus_walk, audit_api_net, audit_api_frames, audit_text_rect, audit_text_ink_x, deco_per_line_rows, AUDIT_CSS_RED_SVG,
    to_string: (x) => String(x), String,
  },
};
