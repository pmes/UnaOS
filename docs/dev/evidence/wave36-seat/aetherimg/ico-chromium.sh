#!/bin/bash
# AETHER-ICO (SR1700): what Chromium shows for each file of still_core's tests/ico.rs. $1 = the browser (headless), $2 = an empty folder.
#   STILL_OUT=$2 cargo test -p still_core --test ico -- --ignored write_them
# Prints: name, size, FNV-1a 64 over the pixels, the colour of one not opaque left out (a canvas gives it back rounded).
set -e
python3 - "$2" <<'P'
import base64, json, os, sys
d = sys.argv[1]
L = [(f[:-4], base64.b64encode(open(os.path.join(d, f), 'rb').read()).decode()) for f in sorted(os.listdir(d)) if f.endswith('.ico')]
open(os.path.join(d, 'ask.html'), 'w').write('<pre id=o></pre><script>const L=' + json.dumps(L) + ''';(async()=>{let o='';for(const [f,u] of L){const i=new Image();
const ok=await new Promise(r=>{i.onload=()=>r(1);i.onerror=()=>r(0);i.src='data:image/x-icon;base64,'+u});if(!ok){o+=f+' not shown\\n';continue}
const c=document.createElement('canvas');c.width=i.naturalWidth;c.height=i.naturalHeight;const x=c.getContext('2d');x.drawImage(i,0,0);
const p=x.getImageData(0,0,c.width,c.height).data;let h=0xcbf29ce484222325n;for(let k=0;k<p.length;k++){const v=(k&3)==3||p[k|3]==255?p[k]:0;h=BigInt.asUintN(64,(h^BigInt(v))*0x100000001b3n)}
o+=f+' '+c.width+' '+c.height+' '+h.toString(16)+'\\n'}document.getElementById('o').textContent=o})()</script>''')
P
"$1" --no-sandbox --disable-gpu --virtual-time-budget=20000 --dump-dom "file://$(realpath "$2")/ask.html" 2>/dev/null | sed -n 's/.*<pre id="o">//;/<\/pre>/q;p' | sed 's/<\/pre>.*//'
