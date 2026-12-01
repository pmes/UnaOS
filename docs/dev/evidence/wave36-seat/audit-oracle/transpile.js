// AETHERAUDITORACLECHECK (SR1285) scratch: extract the audit tests from engine_tests.rs and transpile each body
// (a small Rust subset) into an async JS function over runtime.js's shims of the same helper names.
'use strict';
const fs = require('fs');

// ---------- lexer ----------
function lex(src) {
  const t = [];
  let i = 0;
  const n = src.length;
  const isId = (c) => /[A-Za-z0-9_]/.test(c);
  while (i < n) {
    const c = src[i];
    if (/\s/.test(c)) { i++; continue; }
    if (src.startsWith('//', i)) { while (i < n && src[i] !== '\n') i++; continue; }
    if (src.startsWith('/*', i)) { i = src.indexOf('*/', i) + 2; continue; }
    // raw strings r"..." r#"..."#
    let m = /^r(#*)"/.exec(src.slice(i, i + 10));
    if (m && (i === 0 || !isId(src[i - 1]))) {
      const hashes = m[1];
      const start = i + m[0].length;
      const end = src.indexOf('"' + hashes, start);
      if (end < 0) throw new Error('unterminated raw string');
      t.push({ k: 'str', v: src.slice(start, end) });
      i = end + 1 + hashes.length;
      continue;
    }
    if (c === 'b' && src[i + 1] === '"') { i++; continue; } // byte string: treat as string
    if (c === '"') {
      let j = i + 1, v = '';
      while (src[j] !== '"') {
        if (j >= n) throw new Error('unterminated string');
        if (src[j] === '\\') {
          const e = src[j + 1];
          if (e === 'n') v += '\n'; else if (e === 't') v += '\t'; else if (e === 'r') v += '\r';
          else if (e === '0') v += '\0';
          else if (e === '\\') v += '\\'; else if (e === '"') v += '"'; else if (e === "'") v += "'";
          else if (e === 'u') { const k = src.indexOf('}', j); v += String.fromCodePoint(parseInt(src.slice(j + 3, k), 16)); j = k - 1; }
          else if (e === 'x') { v += String.fromCharCode(parseInt(src.slice(j + 2, j + 4), 16)); j += 2; }
          else if (e === '\n') { j += 2; while (/\s/.test(src[j])) j++; continue; }
          else v += e;
          j += 2;
        } else { v += src[j]; j++; }
      }
      t.push({ k: 'str', v });
      i = j + 1;
      continue;
    }
    if (c === "'") {
      // char literal or lifetime
      m = /^'(\\u\{[0-9a-fA-F]+\}|\\.|[^\\'])'/u.exec(src.slice(i, i + 12));
      if (m) {
        let v = m[1];
        if (v.startsWith('\\u')) v = String.fromCodePoint(parseInt(v.slice(3, -1), 16));
        else if (v === '\\n') v = '\n'; else if (v === '\\t') v = '\t'; else if (v === "\\'") v = "'"; else if (v === '\\\\') v = '\\';
        t.push({ k: 'str', v }); i += m[0].length; continue;
      }
      i++; while (isId(src[i])) i++; continue; // lifetime
    }
    m = /^[0-9][0-9_]*(\.[0-9][0-9_]*)?([eE][+-]?[0-9]+)?(f64|f32|usize|u8|u16|u32|u64|i32|i64|isize)?/.exec(src.slice(i, i + 40));
    if (m && /[0-9]/.test(c)) {
      // `1..2` must not lex as 1. then .2
      let s = m[0];
      if (src.slice(i + (m[0].split('.')[0]).length, i + (m[0].split('.')[0]).length + 2) === '..') s = m[0].split('.')[0].replace(/(f64|f32|usize|u8|u16|u32|u64|i32|i64|isize)$/, '');
      t.push({ k: 'num', v: s.replace(/_/g, '').replace(/(f64|f32|usize|u8|u16|u32|u64|i32|i64|isize)$/, '') });
      i += s.length; continue;
    }
    if (isId(c)) {
      let j = i; while (j < n && isId(src[j])) j++;
      t.push({ k: 'id', v: src.slice(i, j) }); i = j; continue;
    }
    const ops = ['..=', '::', '->', '=>', '==', '!=', '<=', '>=', '&&', '||', '+=', '-=', '*=', '/=', '..'];
    const op = ops.find((o) => src.startsWith(o, i));
    if (op) { t.push({ k: 'p', v: op }); i += op.length; continue; }
    t.push({ k: 'p', v: c }); i++;
  }
  return t;
}

// ---------- group tree ----------
function tree(toks) {
  const root = { k: 'g', open: '', items: [] };
  const st = [root];
  for (const x of toks) {
    if (x.k === 'p' && '([{'.includes(x.v)) { const g = { k: 'g', open: x.v, items: [] }; st[st.length - 1].items.push(g); st.push(g); }
    else if (x.k === 'p' && ')]}'.includes(x.v)) { st.pop(); }
    else st[st.length - 1].items.push(x);
  }
  return root;
}

const ASYNC = new Set(('audit_css_engine audit_css_cs audit_css_fit_engine audit_css_stack_px audit_css_media audit_css_supports audit_css_count ' +
  'audit_css_overlay_hit audit_css_unit_width audit_forms_type audit_forms_nav audit_forms_focus_walk audit_js_net audit_js_page audit_js_probe ' +
  'audit_text_rect audit_text_ink_x imgalt_rect imgalt_px imgalt_ink click_id key js_page_eval js_num live_loop_frames live_loop_engine ' +
  'live_loop_log sel_engine deco_per_line_rows fontface_net_engine sleep dom_by_id cs').split(' '));
const ENGINE_METHODS = new Set('render_frame tick handle_event take_pending_nav surface box_of eval_string eval_number'.split(' '));

const isExprEnd = (x) => x && ((x.k === 'id' && !['return', 'in', 'let', 'mut', 'if', 'else', 'match'].includes(x.v)) || x.k === 'num' || x.k === 'str' || x.k === 'g' || (x.k === 'p' && (x.v === '?' || x.v === '!')) || x.k === 'js');

function jsStr(s) { return JSON.stringify(s); }

// Rust format string -> JS template literal; args are already-emitted JS expressions.
function fmt(f, args) {
  let out = '', ai = 0, i = 0;
  const named = {};
  for (const a of args) { const m = /^\s*([a-z_][a-z0-9_]*)\s*=\s*([\s\S]*)$/.exec(a); if (m && !m[2].startsWith('=')) named[m[1]] = m[2]; }
  const pos = args.filter((a) => !/^\s*[a-z_][a-z0-9_]*\s*=[^=]/.test(a));
  while (i < f.length) {
    if (f.startsWith('{{', i)) { out += '{'; i += 2; continue; }
    if (f.startsWith('}}', i)) { out += '}'; i += 2; continue; }
    if (f[i] === '{') {
      const j = f.indexOf('}', i);
      const spec = f.slice(i + 1, j);
      const [name, sp = ''] = spec.split(':');
      let expr = name === '' ? pos[ai++] : (/^[0-9]+$/.test(name) ? pos[+name] : (named[name] || name));
      let m;
      if (sp.includes('?')) expr = `dbg(${expr})`;
      else if ((m = /\.([0-9]+)/.exec(sp))) expr = `fix(${expr}, ${m[1]})`;
      else expr = `disp(${expr})`;
      out += '${' + expr + '}';
      i = j + 1; continue;
    }
    const ch = f[i];
    out += ch === '`' ? '\\`' : ch === '\\' ? '\\\\' : (ch === '$' && f[i + 1] === '{') ? '\\$' : ch;
    i++;
  }
  return '`' + out + '`';
}

// split a group's items at top-level commas
function splitComma(items) {
  const parts = [[]];
  for (const x of items) { if (x.k === 'p' && x.v === ',') parts.push([]); else parts[parts.length - 1].push(x); }
  if (parts.length && parts[parts.length - 1].length === 0) parts.pop();
  return parts;
}

function pattern(items) {
  // let-patterns: (a, b) -> [a, b]; &x -> x; mut x -> x
  let s = '';
  for (const x of items) {
    if (x.k === 'id' && x.v === 'mut') continue;
    if (x.k === 'p' && x.v === '&') continue;
    if (x.k === 'g' && x.open === '(') { s += '[' + splitComma(x.items).map(pattern).join(', ') + ']'; continue; }
    if (x.k === 'id') s += x.v === '_' ? '_u' + (pattern.n = (pattern.n || 0) + 1) : x.v;
    else if (x.k === 'p' && x.v === ',') s += ', ';
  }
  return s;
}

// emit a sequence of items as JS
function emit(items, ctx = {}) {
  const out = []; // pieces: {s, prim: bool}
  let i = 0;
  const push = (s, prim = false) => out.push({ s, prim });
  // start index of the trailing primary chain in out
  const chainStart = () => {
    let j = out.length - 1;
    while (j > 0 && out[j].cont) j--;
    return j;
  };
  while (i < items.length) {
    const x = items[i];
    const prev = i > 0 ? items[i - 1] : null;
    const next = items[i + 1];
    if (x.k === 'id' && x.v === 'let') {
      // let <pat> [: Type] = expr ;
      let j = i + 1; const pat = [];
      while (j < items.length && !(items[j].k === 'p' && (items[j].v === '=' || items[j].v === ':' || items[j].v === ';'))) pat.push(items[j++]);
      if (items[j] && items[j].v === ':') { while (j < items.length && !(items[j].k === 'p' && (items[j].v === '=' || items[j].v === ';'))) j++; }
      if (items[j] && items[j].v === '=') return 'let ' + pattern(pat) + ' = await (' + emit(items.slice(j + 1), ctx) + ')';
      push('let ' + pattern(pat) + ' ');
      i = j; continue;
    }
    if (x.k === 'id' && (x.v === 'if' || x.v === 'while')) {
      let j = i + 1; const cond = [];
      while (j < items.length && !(items[j].k === 'g' && items[j].open === '{')) cond.push(items[j++]);
      push(`${x.v} (await (${emit(cond, ctx)})) `);
      i = j; continue;
    }
    if (x.k === 'id' && x.v === 'for') {
      let j = i + 1; const pat = []; const it = [];
      while (!(items[j].k === 'id' && items[j].v === 'in')) pat.push(items[j++]);
      j++;
      while (!(items[j].k === 'g' && items[j].open === '{')) it.push(items[j++]);
      push(`for (const ${pattern(pat)} of await (${emit(it, ctx)})) `);
      i = j; continue;
    }
    if (x.k === 'id' && x.v === 'else') { push(' else '); i++; continue; }
    if (x.k === 'id' && (x.v === 'mut' || x.v === 'move')) { i++; continue; }
    if (x.k === 'id' && x.v === 'as') {
      const ty = next.v; i += 2;
      const cs = chainStart();
      const inner = out.splice(cs).map((p) => p.s).join('');
      push(/^[ui]/.test(ty) ? `asint(${inner})` : `(${inner})`, true);
      continue;
    }
    if (x.k === 'p' && x.v === '&' && !isExprEnd(prev)) { i++; continue; }
    if (x.k === 'p' && x.v === '*' && !isExprEnd(prev)) { i++; continue; }
    if (x.k === 'p' && x.v === '?') { i++; continue; }
    if (x.k === 'p' && (x.v === '..' || x.v === '..=')) {
      // range: lhs is everything emitted so far in this group, rhs the rest
      const lhs = out.splice(0).map((p) => p.s).join('');
      const rhs = emit(items.slice(i + 1), ctx);
      return `range(${lhs || 0}, ${rhs || 'Infinity'}${x.v === '..=' ? ', true' : ''})`;
    }
    if (x.k === 'p' && x.v === '|' && !isExprEnd(prev)) {
      // closure |params| body ; body runs to the end of this item list (callers pass one argument at a time)
      let j = i + 1; const ps = [];
      while (!(items[j].k === 'p' && items[j].v === '|')) ps.push(items[j++]);
      const params = splitComma(ps).map((p) => { const q = []; for (const y of p) { if (y.k === 'p' && y.v === ':') break; q.push(y); } return pattern(q); });
      const body = items.slice(j + 1);
      const isAsync = /await/.test(emit(body, ctx));
      if (body.length === 1 && body[0].k === 'g' && body[0].open === '{') push(`(${isAsync ? 'async ' : ''}(${params.join(', ')}) => ${block(body[0].items, ctx, true)})`, true);
      else push(`(${isAsync ? 'async ' : ''}(${params.join(', ')}) => (${emit(body, ctx)}))`, true);
      return out.map((p) => p.s).join('');
    }
    if (x.k === 'p' && x.v === '|' && !isExprEnd(prev)) { i++; continue; }
    if (x.k === 'p' && x.v === '||' && !isExprEnd(prev)) {
      // zero-arg closure
      const body = items.slice(i + 1);
      const isAsync = /await/.test(emit(body, ctx));
      if (body.length === 1 && body[0].k === 'g' && body[0].open === '{') push(`(${isAsync ? 'async ' : ''}() => ${block(body[0].items, ctx, true)})`, true);
      else push(`(${isAsync ? 'async ' : ''}() => (${emit(body, ctx)}))`, true);
      return out.map((p) => p.s).join('');
    }
    if (x.k === 'id' && next && next.k === 'p' && next.v === '!' && items[i + 2] && items[i + 2].k === 'g') {
      // macro
      const g = items[i + 2];
      const args = splitComma(g.items);
      const ea = (k) => emit(args[k] || [], ctx);
      let s;
      if (x.v === 'format' || x.v === 'panic') {
        s = fmt(args[0][0].v, args.slice(1).map((a) => emit(a, ctx)));
        if (x.v === 'panic') s = `panic(${s})`;
      } else if (x.v === 'assert_eq' || x.v === 'assert_ne') {
        const msg = args[2] ? fmt(args[2][0].v, args.slice(3).map((a) => emit(a, ctx))) : '""';
        s = `await rec_${x.v}(${ea(0)}, ${ea(1)}, ${msg}, ${jsStr(args[2] && args[2][0].v || '')})`;
      } else if (x.v === 'assert') {
        const msg = args[1] ? fmt(args[1][0].v, args.slice(2).map((a) => emit(a, ctx))) : '""';
        s = `await rec_assert(${ea(0)}, ${msg}, ${jsStr(args[1] && args[1][0].v || '')}, ${jsStr(src(args[0]))})`;
      } else if (x.v === 'vec') {
        s = '[' + args.map((a) => emit(a, ctx)).join(', ') + ']';
      } else if (x.v === 'matches') {
        s = `matches_(${ea(0)}, ${jsStr(src(args.slice(1).flat()))})`;
      } else if (x.v === 'println' || x.v === 'eprintln') { s = 'undefined'; }
      else throw new Error('macro ' + x.v);
      push(s, true); i += 3; continue;
    }
    if (x.k === 'id' && next && next.k === 'p' && next.v === '::') {
      // path
      let j = i; const segs = [];
      while (items[j] && items[j].k === 'id') { segs.push(items[j].v); if (items[j + 1] && items[j + 1].v === '::' && items[j + 2] && items[j + 2].k === 'id') j += 2; else break; }
      j++;
      if (items[j] && items[j].v === '::' && items[j + 1] && items[j + 1].v === '<') { // turbofish
        let d = 0; j += 1; do { if (items[j].v === '<') d++; if (items[j].v === '>') d--; j++; } while (d > 0);
      }
      const p = segs.join('::');
      const last = segs[segs.length - 1];
      let s;
      if (segs.includes('Event')) s = `Ev(${jsStr(last)})`;
      else if (p.endsWith('Duration::from_millis')) s = 'ms';
      else if (p.endsWith('Duration::from_secs')) s = 'secs';
      else if (p.endsWith('thread::sleep')) s = 'sleep';
      else if (p.endsWith('Instant::now')) s = 'instant_now';
      else if (p === 'String::new') s = 'string_new';
      else if (p === 'Vec::new') s = 'vec_new';
      else if (p === 'String::from') s = 'String';
      else if (p.startsWith('f64::')) s = 'f64_' + last;
      else if (p.endsWith('INLINE_ICON_ADVANCE')) s = '0';
      else if (p.endsWith('TestRoot::new')) s = 'test_root_new';
      else s = 'PATH_' + segs.join('_');
      if (items[j] && items[j].k === 'g' && items[j].open === '(' && !s.startsWith('Ev(')) { push(`(await ${s}(${splitComma(items[j].items).map((a) => emit(a, ctx)).join(', ')}))`, true); i = j + 1; continue; }
      if (items[j] && items[j].k === 'g' && items[j].open === '(') { push(`${s}(${splitComma(items[j].items).map((a) => emit(a, ctx)).join(', ')})`, true); i = j + 1; continue; }
      push(s, true); i = j; continue;
    }
    if (x.k === 'p' && x.v === '::' && next && next.v === '<') { // turbofish after method name
      let j = i + 1, d = 0; do { if (items[j].v === '<') d++; if (items[j].v === '>') d--; j++; } while (d > 0);
      i = j; continue;
    }
    if (x.k === 'id' && next && next.k === 'g' && next.open === '(' && !(prev && prev.k === 'p' && prev.v === '.')) {
      // free call
      const args = splitComma(next.items).map((a) => emit(a, ctx));
      const name = x.v === 'Some' ? 'Some' : x.v;
      if (name === 'Some' || name === 'Ev') push(`${name}(${args.join(', ')})`, true);
      else push(`(await ${name}(${args.join(', ')}))`, true);
      i += 2; continue;
    }
    if (x.k === 'p' && x.v === '.' && next && next.k === 'id' && items[i + 2] && items[i + 2].k === 'g' && items[i + 2].open === '(') {
      // method call
      let name = next.v;
      const args = splitComma(items[i + 2].items).map((a) => emit(a, ctx));
      const map = { contains: 'contains_', replace: 'replaceAll', len: 'len_', iter: 'iter_', into_iter: 'iter_', collect: 'collect_', count: 'count_', all: 'all_', any: 'any_', last: 'last_', first: 'first_', to_string: 'to_string_', to_owned: 'to_string_', into: 'to_string_', clone: 'clone_', unwrap: 'unwrap_', expect: 'unwrap_', unwrap_or_default: 'unwrap_or_default_', min: 'min_', max: 'max_', find: 'find_', split: 'split_', lines: 'lines_', trim: 'trim_', round: 'round_', abs: 'abs_', floor: 'floor_', ceil: 'ceil_', sum: 'sum_', join: 'join_', map: 'map_', filter: 'filter_', is_empty: 'is_empty_', get: 'get_', position: 'position_', starts_with: 'starts_with_', ends_with: 'ends_with_', rev: 'rev_', enumerate: 'enumerate_', zip: 'zip_', chars: 'chars_', as_str: 'to_string_', as_deref: 'to_string_', cloned: 'iter_', copied: 'iter_', flat_map: 'flat_map_', windows: 'windows_', skip: 'skip_', take: 'take_', nth: 'nth_', unwrap_or: 'unwrap_or_', powi: 'powi_', sqrt: 'sqrt_', is_some_and: 'is_some_and_', map_or: 'map_or_', is_some: 'is_some_', is_none: 'is_none_', to_lowercase: 'to_lowercase_', to_uppercase: 'to_uppercase_', matches: 'matches_count_', split_whitespace: 'split_whitespace_', filter_map: 'filter_map_', elapsed: 'elapsed_', parse: 'parse_', ok: 'ok_', is_ok: 'is_ok_', chunks: 'chunks_', dedup: 'dedup_', sort: 'sort_', push: 'push_', saturating_sub: 'saturating_sub_', signum: 'signum_', trim_end: 'trim_end_', trim_start: 'trim_start_' };
      const asyncM = ENGINE_METHODS.has(name);
      name = map[name] || name;
      if (asyncM) {
        const cs = chainStart();
        const recv = out.splice(cs).map((p) => p.s).join('');
        push(`(await ${recv}.${name}(${args.join(', ')}))`, true);
      } else { const p = { s: `.${name}(${args.join(', ')})`, prim: true, cont: true }; out.push(p); }
      i += 3; continue;
    }
    if (x.k === 'p' && x.v === '.' && next && next.k === 'num') { out.push({ s: `[${next.v}]`, cont: true }); i += 2; continue; }
    if (x.k === 'p' && x.v === '.' && next && next.k === 'id') { out.push({ s: `.${next.v}`, cont: true }); i += 2; continue; }
    if (x.k === 'g' && x.open === '[' ) {
      if (isExprEnd(prev)) { out.push({ s: `.at_(${emit(x.items, ctx)})`, cont: true }); }
      else push('[' + splitComma(x.items).map((a) => emit(a, ctx)).join(', ') + ']', true);
      i++; continue;
    }
    if (x.k === 'g' && x.open === '(') {
      const parts = splitComma(x.items);
      const tup = x.items.some((y) => y.k === 'p' && y.v === ',');
      if (isExprEnd(prev) && prev.k === 'g') { push(`(${parts.map((a) => emit(a, ctx)).join(', ')})`); i++; continue; } // call of an expression
      if (tup) push('[' + parts.map((a) => emit(a, ctx)).join(', ') + ']', true);
      else if (x.items.length === 0) push('null', true);
      else push('(' + emit(x.items, ctx) + ')', true);
      i++; continue;
    }
    if (x.k === 'g' && x.open === '{') { push(block(x.items, ctx, false)); i++; continue; }
    if (x.k === 'str') { push(jsStr(x.v), true); i++; continue; }
    if (x.k === 'num') { push(x.v, true); i++; continue; }
    if (x.k === 'id') {
      const m = { true: 'true', false: 'false', None: 'None', return: 'return' };
      push(m[x.v] || (x.v === 'e' || x.v === 'self' ? x.v : x.v), true); i++; continue;
    }
    if (x.k === 'p' && x.v === ';') { push(';\n'); i++; continue; }
    if (x.k === 'p' && x.v === '==') { push(' eq_ '); i++; continue; }
    if (x.k === 'p' && x.v === '!=') { push(' ne_ '); i++; continue; }
    push(' ' + x.v + ' '); i++;
  }
  return out.map((p) => p.s).join('').replace(/ eq_ /g, ' ==EQ== ').replace(/ ne_ /g, ' ==NE== ');
}

// a {...} block; `ret`: the trailing expression (no `;`) is returned
function block(items, ctx, ret) {
  // split into statements at top-level ';' (keeping groups); a statement ending with a `{}` group needs no ';'
  const stmts = [];
  let cur = [];
  for (let k = 0; k < items.length; k++) {
    const x = items[k];
    cur.push(x);
    if (x.k === 'p' && x.v === ';') { stmts.push({ items: cur.slice(0, -1), semi: true }); cur = []; }
    else if (x.k === 'g' && x.open === '{' && !(items[k + 1] && items[k + 1].k === 'id' && items[k + 1].v === 'else') && cur[0] && cur[0].k === 'id' && ['if', 'for', 'while'].includes(cur[0].v)) { stmts.push({ items: cur, semi: false, ctl: true }); cur = []; }
  }
  if (cur.length) stmts.push({ items: cur, semi: false });
  const lines = stmts.map((s, k) => {
    const e = eqfix(emit(s.items, ctx));
    if (ret && k === stmts.length - 1 && !s.semi && !s.ctl) return 'return ' + e + ';';
    return e + (s.ctl ? '' : ';');
  });
  return '{\n' + lines.join('\n') + '\n}';
}

// a == b -> eq(a, b) at top level of a statement is hard in general; we use a sentinel and rewrite by splitting on it
function eqfix(s) {
  // rewrite `A ==EQ== B` where A/B are delimited by && || ( , ; and statement ends: do it with a tiny scanner
  const toks = s.split(/(==EQ==|==NE==)/);
  if (toks.length === 1) return s;
  // fallback: loose equality through a helper on primitives is enough for our values when both sides are strings/numbers;
  // arrays need deep: replace with a function call by scanning backwards/forwards for delimiters
  let out = toks[0];
  for (let k = 1; k < toks.length; k += 2) {
    const op = toks[k] === '==EQ==' ? 'eq' : 'ne';
    // left operand: from out's end back to a delimiter at depth 0
    let d = 0, j = out.length - 1;
    for (; j >= 0; j--) {
      const c = out[j];
      if (')]}'.includes(c)) d++;
      else if ('([{'.includes(c)) { if (d === 0) break; d--; }
      else if (d === 0 && (out.startsWith('&&', j - 1) || out.startsWith('||', j - 1) || c === ',' || c === ';' || c === '\n' || out.startsWith('=>', j - 1) || out.startsWith('return ', j - 6))) break;
      else if (d === 0 && c === '=' && out[j - 1] !== '=' && out[j - 1] !== '!' && out[j - 1] !== '<' && out[j - 1] !== '>' && out[j + 1] !== '=') break;
    }
    const left = out.slice(j + 1);
    out = out.slice(0, j + 1);
    let r = toks[k + 1]; d = 0; let m = 0;
    for (; m < r.length; m++) {
      const c = r[m];
      if ('([{'.includes(c)) d++;
      else if (')]}'.includes(c)) { if (d === 0) break; d--; }
      else if (d === 0 && (r.startsWith('&&', m) || r.startsWith('||', m) || c === ',' || c === ';' || c === '\n' || r.startsWith('==EQ==', m) || r.startsWith('==NE==', m))) break;
    }
    out += `${op}(${left.trim()}, ${r.slice(0, m).trim()})`;
    toks[k + 1] = r.slice(m);
    if (k + 2 >= toks.length) out += toks[k + 1];
  }
  return out;
}

function src(items) {
  return items.map((x) => x.k === 'str' ? JSON.stringify(x.v) : x.k === 'g' ? x.open + src(x.items) + ({ '(': ')', '[': ']', '{': '}' })[x.open] : x.v).join(' ');
}

// ---------- extraction ----------
function extract(file, prefixes) {
  const text = fs.readFileSync(file, 'utf8');
  const lines = text.split('\n');
  const tests = [];
  for (let ln = 0; ln < lines.length; ln++) {
    const m = /^    fn ((audit_(?:css|js|forms|text|api))_[a-z0-9_]+)\(\) \{$/.exec(lines[ln]);
    if (!m || !prefixes.includes(m[2])) continue;
    if (lines[ln - 1].trim() !== '#[test]' && !lines[ln - 1].trim().startsWith('#[')) continue;
    let k = ln - 1; while (lines[k].trim().startsWith('#[')) k--;
    const doc = [];
    while (lines[k].trim().startsWith('///')) { doc.unshift(lines[k].trim().replace(/^\/\/\/ ?/, '')); k--; }
    // body: brace match by lexing from the fn line
    let end = ln + 1;
    for (; ; end++) { if (lines[end] === '    }') break; }
    tests.push({ name: m[1], audit: m[2], line: ln + 1, doc: doc.join(' '), body: lines.slice(ln + 1, end).join('\n'), endLine: end + 1 });
  }
  return tests;
}

function transpile(body) {
  pattern.n = 0;
  body = body.replace(/\bmove\s*\|/g, '|').replace(/::<(?:[^<>()]|<(?:[^<>()]|<[^<>()]*>)*>)*>/g, '');
  const g = tree(lex(body));
  return 'async () => ' + block(g.items, {}, false);
}

// module-level `const NAME: &str = <string>;` in the file -> name -> value
function consts(file) {
  const out = {};
  const text = fs.readFileSync(file, 'utf8');
  const re = /^    const ([A-Z0-9_]+): &str = /gm;
  let m;
  while ((m = re.exec(text))) {
    let from = m.index + m[0].length, k = from;
    for (let tries = 0; tries < 50; tries++) {
      k = text.indexOf(';\n', k); if (k < 0) break;
      try { const t = lex(text.slice(from, k)); if (t.length === 1 && t[0].k === 'str') { out[m[1]] = t[0].v; break; } } catch (_) {}
      k += 2;
    }
  }
  return out;
}
module.exports = { extract, transpile, lex, consts };

if (require.main === module) {
  const [, , file, ...pre] = process.argv;
  const tests = extract(file, pre.length ? pre : ['audit_text']);
  let ok = 0;
  for (const t of tests) {
    try { const js = transpile(t.body); new Function('return ' + js.replace(/^async /, 'async ')); ok++; }
    catch (e) { console.log('FAIL', t.name, e.message); }
  }
  console.log(tests.length, 'tests,', ok, 'transpiled');
}
