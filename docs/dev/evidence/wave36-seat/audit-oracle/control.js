// AETHERFONTHERMETIC (LEDGER SR1303) control: does Chromium measure with the oracle's font set? The same page is
// measured on the machine's fontconfig (ORACLE_SYSTEM_FONTS=1) and on the hermetic set (default); the hermetic run's
// `sans-serif` must equal its named 'Inter Variable' and differ from 'Liberation Sans' on a machine that has it.
// node --max-old-space-size=768 control.js     (offline: the resolver maps every host to NOTFOUND; requests are listed)
'use strict';
const { chromium } = require('playwright');
const rt = require('./runtime');
(async () => {
  const b = await chromium.launch({ env: rt.fontEnv(), args: ['--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1, EXCLUDE localhost', '--disable-background-networking', '--disable-component-update', '--no-pings'] });
  const ctx = await b.newContext({ viewport: { width: 400, height: 200 }, deviceScaleFactor: 1 });
  const reqs = []; ctx.on('request', (r) => reqs.push(r.url()));
  const p = await ctx.newPage();
  const cdp = await ctx.newCDPSession(p);
  if (rt.FONTS) await cdp.send('Page.setFontFamilies', { fontFamilies: rt.FONTS.families });
  const fams = ['initial', 'serif', 'sans-serif', 'monospace', 'system-ui', 'cursive', 'Arial', "'Inter Variable'", "'Noto Sans'", "'JetBrains Mono'", "'Liberation Sans'"];
  await p.setContent('<body style="margin:0">' + fams.map((f, i) => `<div><span id="s${i}" style="font-family:${f};font-size:16px">Hamburgefonstiv 0123</span></div>`).join('') + '</body>');
  for (let i = 0; i < fams.length; i++) {
    const w = await p.evaluate((id) => document.getElementById(id).getBoundingClientRect().width, 's' + i);
    console.log(`${rt.FONTS ? 'hermetic' : 'system  '} ${fams[i].padEnd(18)} ${w}`);
  }
  console.log('requests ' + JSON.stringify(reqs));
  await b.close();
  process.exit(0);
})();
