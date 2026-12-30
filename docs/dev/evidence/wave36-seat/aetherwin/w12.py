# crossorigin on pictures and films: what is asked, what leave is, what is shown and what is read.
import urllib.parse,base64
PNG=base64.b64decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=='); FILM=open('film.webm','rb').read()
def do_GET(h):
    u=urllib.parse.urlparse(h.path); q=dict(urllib.parse.parse_qsl(u.query,keep_blank_values=True)); o=h.headers.get('Origin')
    if u.path in('/i','/v','/r'): LOG.append('%s origin=%s cookie=%s mode=%s'%(h.path.replace(str(P),'P'),(o or 'None').replace(str(P),'P'),'yes' if h.headers.get('Cookie') else 'no',h.headers.get('Sec-Fetch-Mode')))
    b,t=(PNG,'image/png') if u.path=='/i' else (FILM,'video/webm') if u.path=='/v' else (PAGES['/p'].encode(),'text/html') if u.path=='/p' else (b'','text/plain')
    if u.path=='/r': h.send_response(302); h.send_header('Location',q['to'])
    else: h.send_response(200)
    h.send_header('Content-Type',t); h.send_header('Content-Length',str(len(b)))
    if 'keep' in q: h.send_header('Cache-Control','max-age=600')
    if 'acao' in q: h.send_header('Access-Control-Allow-Origin',o or 'none' if q['acao']=='me' else q['acao'])
    if 'cred' in q: h.send_header('Access-Control-Allow-Credentials',q['cred'])
    h.end_headers(); h.wfile.write(b)
H.do_GET=do_GET
J="""var A=location.origin,B='%s',out=[],E=encodeURIComponent;
const load=(t,u,c)=>new Promise(r=>{var e=document.createElement(t);if(c!==null)e.setAttribute('crossorigin',c);e.onload=e.onloadeddata=()=>r(e);e.onerror=()=>r(null);if(t=='video'){e.muted=true;e.play().catch(()=>0)}e.src=u;setTimeout(()=>r(null),2000)});
const read=e=>{if(!e)return 'error';var x=document.createElement('canvas').getContext('2d');x.drawImage(e,0,0);try{x.getImageData(0,0,1,1);return 'read'}catch(q){return q.name}};
(async()=>{var n=0;for(const t of ['img','video']){const p=t=='img'?'/i':'/v';for(const [name,u] of [
 ['no header',B+p+'?'],['*',B+p+'?acao=*'],['*, cred true',B+p+'?acao=*&cred=true'],['my origin',B+p+'?acao=me'],['my origin, cred true',B+p+'?acao=me&cred=true'],['my origin, cred TRUE',B+p+'?acao=me&cred=TRUE'],['another origin',B+p+'?acao=http://x.localhost'],['null',B+p+'?acao=null'],
 ['same site',A+p+'?'],['same, on to * ',A+'/r?to='+E(B+p+'?acao=*')],['same, on to null',A+'/r?to='+E(B+p+'?acao=null')],['same, on to no header',A+'/r?to='+E(B+p+'?')],['* on to same, no header',B+'/r?acao=*&to='+E(A+p+'?')],['* on to same, *',B+'/r?acao=*&to='+E(A+p+'?acao=*')],['no header on to same',B+'/r?to='+E(A+p+'?acao=*')],['data:','data:image/svg+xml,'+E("<svg xmlns='http://www.w3.org/2000/svg' width='4' height='4'/>")]])
  for(const c of [null,'anonymous','','nonsense','use-credentials']){if(t=='video'&&name=='data:')continue;if((c===''||c=='nonsense')&&name!='*')continue;
   out.push(t+' | '+name+' | '+(c===null?'none':'"'+c+'"')+' | '+read(await load(t,u+(u.startsWith('data:')||u.includes('/r?')?'':'&n='+n++),c)))}
  const k=B+p+'?keep=1&acao=*&k='; for(const [name,a,b] of [['plain, then anonymous',null,'anonymous'],['anonymous, then plain','anonymous',null],['plain, then use-credentials',null,'use-credentials']]){const u=k+E(name);var x=read(await load(t,u,a)),y=read(await load(t,u,b));out.push(t+' | cached | '+name+' | '+x+' '+y)}
  const g=B+p+'?keep=1&k=none'+t;var x=read(await load(t,g,null)),y=read(await load(t,g,'anonymous')),z=read(await load(t,g,null));out.push(t+' | cached, no header | plain, anonymous, plain | '+x+' '+y+' '+z);
  if(t=='img'){var i=await load(t,B+p+'?acao=*&late=1',null);var a=read(i);i.crossOrigin='anonymous';await new Promise(r=>{i.onload=i.onerror=r;setTimeout(r,500)});out.push('img | set later | plain, then anonymous | '+a+' '+read(i.naturalWidth?i:null))}
 }out.push('done')})()"""%B
PAGES['/p']='<script>'+J+'</script>'
s.call('Network.setCookie',name='c',value='1',url=B); LOG.clear(); s.call('Page.navigate',url=A+'/p')
for _ in range(300):
    time.sleep(.5); t=str(s.eval("out.join('\\n')"))
    if t.endswith('done'): break
print(t); print('## asked'); print('\n'.join(l for l in LOG if '/i' in l and 'n=' in l or '/r' in l or 'k=' in l))
