// AETHERAUDITORACLECHECK (SR1285) scratch runner: node run.js <out.jsonl> <shard> <nshards> <audit prefix...> [--only name,name]
'use strict';
const fs = require('fs');
const path = require('path');
const { extract, transpile } = require('./transpile');
const rt = require('./runtime');
let manual = {};
try { manual = require('./manual'); } catch (_) {}

const FILE = process.env.ET || path.resolve(__dirname, '../../../../../handlers/aether/src/engine_tests.rs');
(async () => {
  const args = process.argv.slice(2);
  const onlyIx = args.indexOf('--only');
  const only = onlyIx >= 0 ? new Set(args.splice(onlyIx, 2)[1].split(',')) : null;
  const [out, shard, nsh, ...pre] = args;
  let tests = extract(FILE, pre).filter((t, i) => i % +nsh === +shard);
  if (only) tests = tests.filter((t) => only.has(t.name));
  await rt.launch();
  const C = require('./transpile').consts(FILE);
  for (const [k, v] of Object.entries(C)) if (!(k in rt.scope)) rt.scope[k] = v;
  const names = Object.keys(rt.scope);
  const vals = names.map((n) => rt.scope[n]);
  const fd = fs.openSync(out, 'a');
  for (const t of tests) {
    const rec = { name: t.name, audit: t.audit, line: t.line, asserts: [], errors: [], requests: [], blocked: [], popups: 0, engines: [], manual: !!manual[t.name] };
    rt.setRec(rec);
    let js = '';
    try {
      js = manual[t.name] ? manual[t.name] : transpile(t.body.replace(/\.js_engine\s*\.as_mut\(\)\s*\.unwrap\(\)\s*\./g, '.'));
      const fn = new Function(...names, 'return (' + js + ')')(...vals);
      let to;
      await Promise.race([fn(), new Promise((_, rej) => { to = setTimeout(() => rej(new Error('timeout 45s')), 45000); })]);
      clearTimeout(to);
    } catch (x) { rec.errors.push('run: ' + String(x && x.message || x).split('\n')[0]); }
    await rt.closeAll();
    delete rec.engines;
    rec.js = js;
    fs.writeSync(fd, JSON.stringify(rec) + '\n');
    const pass = rec.asserts.length && rec.asserts.every((a) => a.pass);
    console.log(`${pass ? 'PASS' : 'FAIL'} ${rec.errors.length ? 'ERR ' : ''}${t.name}`);
  }
  fs.closeSync(fd);
  process.exit(0);
})();
