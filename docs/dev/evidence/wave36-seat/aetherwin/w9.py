# The origin-clean flag: sources by ways in by read-backs.
import base64,urllib.parse
PNG=base64.b64decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==')
def do_GET(h):
    u=urllib.parse.urlparse(h.path); q=dict(urllib.parse.parse_qsl(u.query))
    if u.path=='/r': h.send_response(302); h.send_header('Location',q['to']); h.send_header('Access-Control-Allow-Origin','*'); h.send_header('Content-Length','0'); h.end_headers(); return
    if u.path=='/i': b=PNG; t='image/png'
    elif u.path=='/v': b=FILM; t='video/webm'
    elif u.path=='/p': b=PAGES['/p'].encode(); t='text/html'
    else: b=b''; t='text/plain'
    h.send_response(200); h.send_header('Content-Type',t); h.send_header('Content-Length',str(len(b)))
    if 'cors' in q: h.send_header('Access-Control-Allow-Origin','*')
    h.end_headers(); h.wfile.write(b)
H.do_GET=do_GET
FILM=b''
J="""var B='%s',A=location.origin;var out=[];
const load=(t,u,c)=>new Promise((r,j)=>{var e=document.createElement(t);if(c)e.crossOrigin=c;e.onload=e.onloadeddata=()=>r(e);e.onerror=()=>j({name:'no load'});e.src=u;if(t=='video'){e.muted=true;e.play().catch(()=>0)}});
const cv=()=>{var c=document.createElement('canvas');c.width=c.height=8;return c}, x=c=>c.getContext('2d');
const T=async f=>{try{var r=await f();return r===undefined?'ok':String(r)}catch(e){return e.name}};
const reads=async c=>[await T(()=>{x(c).getImageData(0,0,1,1)}),await T(()=>{c.toDataURL()}),await T(()=>new Promise((r,j)=>{try{c.toBlob(b=>r(b?'ok':'null'))}catch(e){j(e)}}))].join(' ');
(async()=>{
 const S={'same site':()=>load('img',A+'/i'),'another site':()=>load('img',B+'/i'),'another, crossorigin':()=>load('img',B+'/i?cors=1','anonymous'),'another gives leave, not asked':()=>load('img',B+'/i?cors=1'),
  'same, sent to another':()=>load('img',A+'/r?to='+encodeURIComponent(B+'/i')),'another, sent back':()=>load('img',B+'/r?to='+encodeURIComponent(A+'/i')),'data:':()=>load('img','data:image/svg+xml,'+encodeURIComponent("<svg xmlns='http://www.w3.org/2000/svg' width='4' height='4'><rect width='4' height='4'/></svg>")),
  'blob:':async()=>load('img',URL.createObjectURL(await (await fetch('/i')).blob())),'film of the same':()=>load('video',A+'/v'),'film of another':()=>load('video',B+'/v'),'film of another, crossorigin':()=>load('video',B+'/v?cors=1','anonymous')};
 for(const n in S){let s;try{s=await S[n]()}catch(e){out.push(n+' | '+e.name);continue}
  const row=async(w,f)=>out.push(n+' | '+w+' | '+await f());
  await row('drawImage',async()=>{var c=cv();x(c).drawImage(s,0,0);return reads(c)});
  if(/^(same site|another site|film of another)$/.test(n)){
  await row('drawn outside',async()=>{var c=cv();x(c).drawImage(s,100,100);return reads(c)});
  await row('drawn with alpha 0',async()=>{var c=cv();x(c).globalAlpha=0;x(c).drawImage(s,0,0);return reads(c)});
  await row('drawn 0 wide',async()=>{var c=cv();x(c).drawImage(s,0,0,0,0);return reads(c)});
  await row('pattern made',async()=>{var c=cv();x(c).createPattern(s,'repeat');return reads(c)});
  await row('pattern set',async()=>{var c=cv();x(c).fillStyle=x(c).createPattern(s,'repeat');return reads(c)});
  await row('pattern filled',async()=>{var c=cv();x(c).fillStyle=x(c).createPattern(s,'repeat');x(c).fillRect(0,0,9,9);return reads(c)});
  await row('pattern stroked',async()=>{var c=cv();x(c).strokeStyle=x(c).createPattern(s,'repeat');x(c).strokeRect(1,1,3,3);return reads(c)});
  await row('canvas of canvas',async()=>{var c=cv(),d=cv();x(c).drawImage(s,0,0);x(d).drawImage(c,0,0);return reads(d)});
  await row('bitmap',async()=>{var c=cv();x(c).drawImage(await createImageBitmap(s),0,0);return reads(c)});
  await row('bitmap of a tainted canvas',async()=>{var c=cv(),d=cv();x(c).drawImage(s,0,0);x(d).drawImage(await createImageBitmap(c),0,0);return reads(d)});
  await row('bitmap cloned',async()=>T(async()=>{var c=cv();x(c).drawImage(structuredClone(await createImageBitmap(s)),0,0);return reads(c)}));
  await row('bitmap transferred',async()=>T(async()=>{var b=await createImageBitmap(s);var c=cv();x(c).drawImage(structuredClone(b,{transfer:[b]}),0,0);return reads(c)}));
  await row('offscreen',async()=>{var o=new OffscreenCanvas(8,8);x(o).drawImage(s,0,0);return [await T(()=>{x(o).getImageData(0,0,1,1)}),await T(()=>o.convertToBlob().then(()=>{})),await T(async()=>{var c=cv();x(c).drawImage(o.transferToImageBitmap(),0,0);return reads(c)}),'then '+await T(()=>{x(o).getImageData(0,0,1,1)})].join(' ')});
  await row('width set again',async()=>{var c=cv();x(c).drawImage(s,0,0);c.width=8;return reads(c)});
  await row('reset()',async()=>{var c=cv();x(c).drawImage(s,0,0);x(c).reset();return reads(c)});
  await row('cleared',async()=>{var c=cv();x(c).drawImage(s,0,0);x(c).clearRect(0,0,9,9);return reads(c)});
  await row('webgl',async()=>{var g=document.createElement('canvas').getContext('webgl');if(!g)return 'no webgl';g.bindTexture(g.TEXTURE_2D,g.createTexture());var d=cv();x(d).drawImage(s,0,0);return [await T(()=>g.texImage2D(g.TEXTURE_2D,0,g.RGBA,g.RGBA,g.UNSIGNED_BYTE,s)),await T(()=>g.texImage2D(g.TEXTURE_2D,0,g.RGBA,g.RGBA,g.UNSIGNED_BYTE,d)),await T(()=>g.texSubImage2D(g.TEXTURE_2D,0,0,0,g.RGBA,g.UNSIGNED_BYTE,s))].join(' ')});
  await row('stream',async()=>{var c=cv();x(c).drawImage(s,0,0);return T(()=>{c.captureStream()})});
  await row('put on a tainted one, measured',async()=>{var c=cv();x(c).drawImage(s,0,0);return [await T(()=>{x(c).putImageData(new ImageData(1,1),0,0)}),await T(()=>x(c).isPointInPath(0,0)),await T(()=>{x(c).createImageData(1,1)})].join(' ')});
 }}
 out.push('done')})()"""%B
MK="""(async()=>{var c=document.createElement('canvas');c.width=c.height=16;var x=c.getContext('2d');var m=new MediaRecorder(c.captureStream(25),{mimeType:'video/webm;codecs=vp8'}),d=[];m.ondataavailable=e=>d.push(e.data);m.start();for(var i=0;i<12;i++){x.fillStyle=i%2?'red':'blue';x.fillRect(0,0,16,16);await new Promise(r=>setTimeout(r,40))}
 await new Promise(r=>{m.onstop=r;m.stop()});var b=new Uint8Array(await new Blob(d).arrayBuffer());return btoa(String.fromCharCode(...b))})()"""
PAGES['/p']='x'; s.call('Page.navigate',url=A+'/p'); time.sleep(.5)
r=s.call('Runtime.evaluate',expression=MK,awaitPromise=True,returnByValue=True); FILM=base64.b64decode(r['result']['value']); open('film.webm','wb').write(FILM); print('film',len(FILM))
PAGES['/p']='<script>'+J+'</script>'; s.call('Page.navigate',url=A+'/p')
for _ in range(60):
    time.sleep(.5); t=str(s.eval("out.join('\\n')"))
    if t.endswith('done'): break
print(t)
