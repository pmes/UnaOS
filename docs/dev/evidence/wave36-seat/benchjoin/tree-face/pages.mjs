// The 41 pages in Chromium: node run.mjs FACE; FACE '' = as the tests are, else a file of fonts/ for all text by @font-face.
import { createRequire } from 'module'; import { writeFileSync } from 'fs';
const { chromium } = createRequire(import.meta.url)('/opt/node22/lib/node_modules/playwright');
const face = process.argv[2] || '', S = process.argv[3];
const rule = face ? `<style>@font-face{font-family:T;src:url(file://ROOT/fonts/${face});font-weight:100 900}*{font-family:T!important}</style>` : '';
const A = (css, body) => [400, 200, `<!doctype html><html><head><style>${css}</style></head><body style="margin:0;font:16px sans-serif">${body}</body></html>`];
const R = ids => `JSON.stringify(${JSON.stringify(ids.split(' '))}.map(i=>{var r=document.getElementById(i).getBoundingClientRect();return [i,r.left,r.top,r.width,r.height]}))`;
const LC = 'one two three four five six seven eight nine ten eleven twelve', P1 = 'one two three four five six seven eight nine ten eleven twelve thirteen';
const fix = (l, s) => A('', `<div style="padding-top:20px"><span id="u" style="text-decoration:${l} rgb(255,0,0);${s}">mmmm</span></div>`);
const J = {
 aethersee: [[800, 600, `<!DOCTYPE html><html><head></head><body><div><span id="r">Three stages of a browser</span></div><div><b id="b">Three stages of a browser</b></div><div><span id="u" style="text-transform:uppercase">Three stages of a browser</span></div></body></html>`], R('r b u')],
 svg_text_ink: [A('', '<svg width="200" height="100" id="s"><text x="10" y="60" font-size="40" fill="rgb(255, 0, 0)">MMM</text></svg>'), R('s'), 'ink'],
 svg_bbox: [A('', '<svg width="200" height="100"><text id="t" x="10" y="60" font-size="40">MMM</text></svg>'), "(b=>b.x+','+b.width)(document.getElementById('t').getBBox())"],
 svg_hit: [A('', '<svg id="s" width="200" height="100"><text id="t" x="10" y="60" font-size="40">MMM</text></svg>'), "document.elementFromPoint(40,45).id"],
 svg_paints: [A('', '<svg width="200" height="60" style="display:block"><text x="10" y="40" font-size="30" fill="rgb(0,0,255)">HH</text></svg>'), '1', 'blue'],
 abs_inline: [A('#s { position: relative; margin-left: 50px } #a { position: absolute; left: 0; top: 0; width: 10px; height: 10px }', '<div style="line-height:20px"><span id="s">xx<i id="a"></i></span></div>'), R('a s')],
 first_letter: [A('#p::first-letter { font-size: 48px }', '<div id="p">Hello</div>'), R('p')],
 bold: [A('', '<div><span id="a">Hello world</span></div><div><span id="b" style="font-weight:700">Hello world</span></div>'), R('a b')],
 lh_normal: [A('', '<div id="d">x</div>'), R('d')],
 tab0: [A('', '<span id="a" style="white-space:pre;tab-size:0">\tb</span>'), R('a')],
 ch: [A('', '<div id="d" style="width:10ch;height:1px"></div>'), R('d')],
 text_top: [A('', '<div style="line-height:40px"><span id="r" style="display:inline-block;width:10px;height:10px"></span>x<span id="v" style="display:inline-block;width:10px;height:10px;vertical-align:text-top"></span></div>'), R('r v')],
 nowrap: [A('', '<div id="d" style="width:100px;overflow:hidden;white-space:nowrap;line-height:20px">the quick brown fox jumps over the lazy dog</div>'), "document.getElementById('d').scrollWidth"],
 minmax: [[1000, 300, '<!doctype html><html><head></head><body style="margin: 0"><div id="fl" style="float: left"><div id="fc" style="max-width: min(90%, 600px)">hello world</div></div><br style="clear: both"><span id="ib" style="display: inline-block"><div id="ic" style="max-width: min(90%, 600px)">hello world</div></span></body></html>'], R('fl fc ib ic')],
 abs_root: [A('#a { position: absolute; width: 10px; height: 10px } #n { height: 10px }', '<div id="p"><span>xx</span><span id="a"></span></div><div id="n"></div>'), R('a n p')],
 abs_para: [A('#a { position: absolute; width: 10px; height: 10px }', '<p id="p">hello<span id="a"></span></p>'), R('a p')],
 hyphen: [A('', '<div style="width:50px;line-height:20px">well-<b id="k">known</b></div>'), R('k')],
 link_whole: [A('', '<div style="width:100px;line-height:20px">aaaa bbbb <a id="l" href="#">cccc dddd</a></div>'), R('l')],
 clamp_flex: [A('.f { width: 100px; line-height: 20px; -webkit-line-clamp: 2; -webkit-box-orient: vertical } #f { display: flex } #p { display: -webkit-box; display: flex }', `<div class="f" id="f">${LC}</div><div class="f" id="p">${LC}</div>`), R('f p')],
 clamp_none: [A('#l { width: 100px; line-height: 20px; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: none }', `<div id="l">${LC}</div>`), R('l')],
 overline: [[400, 600, '<!doctype html><html><head><style>div { margin: 0 0 20px }</style></head><body style="margin:0;font:20px serif;color:black"><div id="ov" style="text-decoration: overline red">Hgjx Hgjx</div><div id="ou" style="text-decoration: overline underline red">Hgjx Hgjx</div><div id="tu2" style="text-decoration: underline red">Hgjx Hgjx</div><div id="ts2" style="text-decoration: line-through red">Hgjx Hgjx</div><div id="all" style="text-decoration-line: line-through overline underline">Hgjx Hgjx</div><div id="po" style="text-decoration: overline red"><span id="pos">Hgjx Hgjx</span></div></body></html>'], R('ov ou tu2 ts2 po'), 'rows'],
 underline: [[400, 600, '<!doctype html><html><head><style>div { margin: 0 0 20px } div, span { text-decoration-color: red }</style></head><body style="margin:0;font:20px serif;color:black"><div id="ua" style="text-decoration-line:underline">gyp gyp</div><div id="uo" style="text-decoration-line:underline;text-underline-offset:4px">gyp gyp</div></body></html>'], R('ua uo'), 'rows'],
 inherit: [[400, 600, '<!doctype html><html><head><style>div { margin: 0 0 20px } div, span, u { text-decoration-color: red } .o { text-underline-offset: 3px }</style></head><body style="margin:0;font:20px serif;color:black"><div class="o"><span id="io" style="text-decoration-line: underline">gyp gyp</span></div><div><span id="ia" style="text-decoration-line: underline">gyp gyp</span></div><div class="o"><u id="iu">gyp gyp</u></div></body></html>'], R('io ia iu'), 'rows'],
 svg_base: [A('', '<div style="line-height:40px">ab<svg id="s" width="20" height="10"><rect width="20" height="10" fill="rgb(255,0,0)"/></svg>cd</div>'), R('s')],
 svg_block: [A('', '<div>ab<svg id="s" style="display:block" width="20" height="10"><rect width="20" height="10" fill="rgb(255,0,0)"/></svg>cd</div>'), R('s')],
 svg_inline: [A('', '<p style="margin:0">Save <svg id="s" width="16" height="16" viewBox="0 0 16 16"><rect width="16" height="16" fill="rgb(255,0,0)"/></svg> now</p>'), R('s')],
 cells: [A('table { border-spacing: 0 } td { padding: 0; vertical-align: baseline; width: 100px }', '<table><tr><td><span id="a" style="font-size:32px">A</span></td><td><span id="b" style="font-size:12px">b</span></td></tr></table>'), R('a b')],
 wrapped: [A('', '<div style="width:100px;line-height:20px">aaaa <a id="s" href="#">bbbb cccc dddd</a></div>'), "(s=>[s.offsetWidth,s.offsetHeight,s.offsetLeft]+'')(document.getElementById('s'))"],
 textarea: [[600, 600, `<!doctype html><html><head><style>body{margin:0;font:16px serif} textarea{display:block;margin:0;width:200px;height:160px;padding:0 0 0 4px;box-sizing:content-box;border:0;font:16px serif;resize:none}</style></head><body><textarea id="w">${P1}\nnext para</textarea><div id="m" style="width:200px;white-space:pre-wrap;overflow-wrap:break-word">${P1}</div></body></html>`], "(()=>{var t=document.getElementById('m').firstChild,r=document.createRange(),o=[],y=null;for(var i=0;i<t.length;i++){r.setStart(t,i);r.setEnd(t,i+1);var b=r.getClientRects();b=b[b.length-1].top;if(y===null||b>y+2){o.push(i);y=b}}return o+''})()"],
 ib_gap: [A('', '<div><span style="display:inline-block;width:20px;height:10px"></span> <span id="b" style="display:inline-block;width:20px;height:10px"></span></div>'), R('b')],
 counters: [A('ol { counter-reset: item; list-style: none; margin: 0; padding: 0 } li::before { content: counters(item, ".") " "; counter-increment: item }', '<ol><li><span id="o">x</span><ol><li><span id="i">x</span></li></ol></li></ol>'), R('o i')],
 tab2: [A('', '<span id="a" style="white-space:pre;tab-size:2">\tb</span>'), R('a')],
 carried_code: [A('', '<div style="width:100px;line-height:20px">aaaa bbbb <code id="c" style="padding:0 4px;font:inherit">cccc</code></div>'), "(e=>{var r=e.getBoundingClientRect();return [r.left,r.top,r.width,e.getClientRects().length]+''})(document.getElementById('c'))"],
 range_word: [A('', '<div id="d" style="line-height:20px">aaa bbbb ccc</div><div style="line-height:20px">aaa <span id="s">bbbb</span> ccc</div>'), "(()=>{var r=document.createRange(),t=document.getElementById('d').firstChild;r.setStart(t,4);r.setEnd(t,8);var a=r.getClientRects()[0],b=document.getElementById('s').getBoundingClientRect();return [a.left,a.width,b.left,b.width]+''})()"],
};
for (const fs of [16, 20, 30]) for (const l of ['overline', 'underline', 'line-through']) J[`deco_${fs}_${l}`] = [fix(l, `font-size:${fs}px`), R('u'), 'rows'];
for (const [n, s] of [['thick', 'font-size:20px;text-decoration-thickness:4px'], ['offset', 'font-size:20px;text-underline-offset:5px']]) for (const l of ['overline', 'underline', 'line-through']) J[`deco_${n}_${l}`] = [fix(l, s), R('u'), 'rows'];
for (const scheme of ['light dark', 'normal', 'dark']) J['scheme_' + scheme.replace(' ', '_')] = [[400, 600, `<!doctype html><html><head><style>:root { color-scheme: ${scheme} } div { margin: 0 0 12px }</style></head><body style="margin:0;font:20px serif"><div><button id="b0">Hello</button></div><div><input id="f0" type="text" style="width:120px"></div><div><button id="br" style="background:rgb(255, 0, 0)">Hello</button></div><div style="color-scheme:normal"><button id="bn">Hello</button></div><p id="t">Text</p></body></html>`], R('b0 f0 bn t'), 'scheme'];
const browser = await chromium.launch({ args: ['--font-render-hinting=none', '--disable-lcd-text', '--force-device-scale-factor=1', '--allow-file-access-from-files', '--host-resolver-rules=MAP * ~NOTFOUND'] });
const asked = {};
const out = {};
for (const [name, [[w, h, html], probe, px]] of Object.entries(J)) {
  const f = `${S}/chrome/page.html`; writeFileSync(f, html.replace('<head>', '<head><meta charset=utf-8>' + rule));
  const page = await browser.newPage({ viewport: { width: w, height: h }, deviceScaleFactor: 1 });
  await page.route('**', r => { const u = r.request().url(); asked[u.split(':')[0]] = (asked[u.split(':')[0]] || 0) + 1; return u.startsWith('file:') || u.startsWith('data:') ? r.continue() : r.abort(); });
  await page.goto('file://' + f); await page.evaluate(() => document.fonts.ready);
  const v = await page.evaluate(probe); out[name] = { v: String(v), px };
  if (px) await page.screenshot({ path: `${S}/chrome/out/${face ? 'T' : 'L'}-${name}.png` });
  await page.close();
}
out.version = browser.version(); console.log('requests by scheme', JSON.stringify(asked)); await browser.close();
writeFileSync(`${S}/chrome/out/${face ? face.split('/')[0] : 'liberation'}.json`, JSON.stringify(out, null, 1));
