# A film with crossorigin that comes in parts: leave on the first and not on a later one; and what blob:, data: and a worker's answers are.
import urllib.parse
FILM=open('film.webm','rb').read()
def do_GET(h):
    u=urllib.parse.urlparse(h.path); q=dict(urllib.parse.parse_qsl(u.query)); r=h.headers.get('Range'); LOG.append('%s range=%s origin=%s'%(h.path,r,h.headers.get('Origin')))
    if u.path!='/v':
        b={'/p':PAGES['/p'],'/sw.js':SW}.get(u.path,'').encode(); h.send_response(200); h.send_header('Content-Type','text/javascript' if u.path=='/sw.js' else 'text/html'); h.send_header('Content-Length',str(len(b))); h.end_headers(); h.wfile.write(b); return
    a=int(r.split('=')[1].split('-')[0]) if r else 0; z=min(a+500,len(FILM)); b=FILM[a:z]
    h.send_response(206); h.send_header('Content-Type','video/webm'); h.send_header('Content-Range','bytes %d-%d/%d'%(a,z-1,len(FILM))); h.send_header('Accept-Ranges','bytes'); h.send_header('Content-Length',str(len(b)))
    if q['leave']=='all' or q['leave']=='first' and a==0 or q['leave']=='later' and a>0: h.send_header('Access-Control-Allow-Origin','*')
    h.end_headers(); h.wfile.write(b)
H.do_GET=do_GET
SW="onfetch=e=>{}"
PAGES['/p']="""<script>var out=[];(async()=>{for(const c of [null,'anonymous'])for(const l of ['all','first','later','none']){await new Promise(r=>{var v=document.createElement('video'),ev=[];v.muted=true;if(c)v.crossOrigin=c;
 for(const k of ['loadedmetadata','loadeddata','ended','error','stalled'])v['on'+k]=()=>ev.push(k);v.src='%s/v?leave='+l;v.play().catch(e=>ev.push('play '+e.name));setTimeout(()=>{var x=document.createElement('canvas').getContext('2d'),a;x.drawImage(v,0,0);try{x.getImageData(0,0,1,1);a='read'}catch(q){a=q.name}
 out.push([c,'leave on '+l,ev.join(),v.error?v.error.code+' '+v.error.message:'no error',a].join(' | '));r()},1500)})}out.push('done')})()</script>"""%B
s.call('Page.navigate',url=A+'/p'); LOG.clear()
for _ in range(60):
    time.sleep(.5); t=str(s.eval("out.join('\\n')"))
    if t.endswith('done'): break
print(t); print('\n'.join(l for l in LOG if '/v' in l).replace(str(P),'P'))
