import base64,json,subprocess,os
d=os.getcwd(); L={}
for n in ['bigp','small-p','p420']:
    L[n]=[base64.b64encode(open(f'f/{n}.jpg','rb').read()).decode()]+[base64.b64encode(open(f'd/{n}.{t}.jpg','rb').read()).decode() for t in range(1,10)]
open('ask.html','w').write('<pre id=o></pre><script>const L='+json.dumps(L)+''';(async()=>{let o='';for(const n in L){let w=null;for(let t=0;t<L[n].length;t++){const i=new Image();const ok=await new Promise(r=>{i.onload=()=>r(1);i.onerror=()=>r(0);i.src='data:image/jpeg;base64,'+L[n][t]});if(!ok){o+=n+' '+t+' not shown\\n';continue}
const c=document.createElement('canvas');c.width=i.naturalWidth;c.height=i.naturalHeight;const x=c.getContext('2d');x.drawImage(i,0,0);const p=x.getImageData(0,0,c.width,c.height).data;if(!w){w=p;continue}
let s=0,z=0,m=0;for(let k=0;k<p.length;k+=4){if(p[k+3]!=255)z++;let g=1;for(let j=0;j<4;j++){const q=Math.abs(p[k+j]-w[k+j]);if(j<3)m+=q;if(q>=6)g=0}s+=g}
o+=n+' '+t+'/10 '+Math.floor(s*400/p.length)+' ('+(m/(p.length*3/4)).toFixed(1)+') transparent '+Math.floor(z*400/p.length)+'\\n'}}document.getElementById('o').textContent=o})()</script>''')
r=subprocess.run(['google-chrome','--headless','--no-sandbox','--disable-gpu','--virtual-time-budget=20000','--dump-dom',f'file://{d}/ask.html'],capture_output=True,text=True).stdout
print(r[r.index('<pre id="o">')+12:r.index('</pre>')])
