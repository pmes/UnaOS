// Chromium's widths of tests/text_oracle/strings.tsv in two faces of the tree (SR2097): node widths.mjs ROOT > handlers/aether/tests/data/tree_widths.tsv
// ROOT: the repository. Its page is a file: page; the browser gets no other address (no name resolves, every other request is refused).
import { createRequire } from 'module'; import { readFileSync, writeFileSync, mkdtempSync } from 'fs';
const { chromium } = createRequire(import.meta.url)(process.env.PLAYWRIGHT || '/opt/node22/lib/node_modules/playwright');
const root = process.argv[2], dir = mkdtempSync((process.env.TMPDIR || '.') + '/tree-widths-');
const rows = readFileSync(root + '/handlers/aether/tests/text_oracle/strings.tsv', 'utf8').split('\n').filter(l => l.trim() && !l.startsWith('#')).map(l => JSON.parse('"' + l.split('\t').slice(3).join('\t').replace(/\\(?!u)/g, '\\\\').replace(/"/g, '\\"') + '"'));
const browser = await chromium.launch({ args: ['--font-render-hinting=none', '--disable-lcd-text', '--allow-file-access-from-files', '--host-resolver-rules=MAP * ~NOTFOUND'] });
console.log(`# Chromium ${browser.version()}: laid-out widths of tests/text_oracle/strings.tsv in faces of fonts/: face	size	row	width`);
for (const [name, file] of [['noto-sans', 'noto-sans/NotoSans-Variable.ttf'], ['jetbrains-mono', 'jetbrains-mono/JetBrainsMono-Variable.ttf']]) for (const size of [12, 16, 24, 48]) {
  const page = await browser.newPage();
  await page.route('**', r => r.request().url().startsWith('file://') ? r.continue() : (console.error('refused', r.request().url()), r.abort()));
  writeFileSync(dir + '/p.html', `<!doctype html><meta charset=utf-8><style>@font-face{font-family:T;src:url(file://${root}/fonts/${file});font-weight:100 900}div{position:absolute;white-space:pre;font:${size}px T}</style>`);
  await page.goto('file://' + dir + '/p.html');
  const w = await page.evaluate(async rows => { await document.fonts.load('16px T'); const out = []; for (const t of rows) { const d = document.createElement('div'); d.textContent = t; document.body.append(d); const r = document.createRange(); r.selectNodeContents(d); out.push(r.getBoundingClientRect().width); } return document.fonts.check('16px T') && [...document.fonts][0].status === 'loaded' ? out : null; }, rows);
  w.forEach((x, i) => console.log([name, size, i, x.toFixed(4)].join('\t'))); await page.close();
}
await browser.close();
