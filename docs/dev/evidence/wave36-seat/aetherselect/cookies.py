"""Which cookies Chromium sends for each kind of request a page makes, and which it keeps from the answer. Everything is on loopback.
Sites: a.localhost (the page), s.a.localhost (its site, another origin), b.localhost (another site)."""
import sys,os,time,threading,http.server,base64,hashlib,re,struct,zlib
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import cdp
LOG=[]; PAGES={}
def png():
    c=lambda t,d: struct.pack('>I',len(d))+t+d+struct.pack('>I',zlib.crc32(t+d))
    return b'\x89PNG\r\n\x1a\n'+c(b'IHDR',struct.pack('>IIBBBBB',1,1,8,2,0,0,0))+c(b'IDAT',zlib.compress(b'\0\0\0\0'))+c(b'IEND',b'')
SET=('strict=1; SameSite=Strict; Path=/','lax=1; SameSite=Lax; Path=/','none=1; SameSite=None; Secure; Path=/','plain=1; Path=/','nosec=1; SameSite=None; Path=/')
class H(http.server.BaseHTTPRequestHandler):
    protocol_version='HTTP/1.1'
    def log_message(s,*a): pass
    def do_POST(s): s.rfile.read(int(s.headers.get('Content-Length') or 0)); s.do_GET()
    def do_GET(s):
        host=s.headers['Host'].split(':')[0]; p,_,q=s.path.partition('?')
        if p.startswith('/k/'):
            ck=s.headers.get('Cookie',''); LOG.append((p[3:],host,' '.join(sorted(c.split('=')[0] for c in ck.split('; ') if c)),s.headers.get('Sec-Fetch-Site','-'),s.headers.get('Sec-Fetch-Mode','-'),s.headers.get('Sec-Fetch-Dest','-')))
        if s.headers.get('Upgrade','').lower()=='websocket':
            k=base64.b64encode(hashlib.sha1((s.headers['Sec-WebSocket-Key']+'258EAFA5-E914-47DA-95CA-C5AB0DC85B11').encode()).digest()).decode()
            s.wfile.write(f'HTTP/1.1 101 x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {k}\r\n\r\n'.encode()); s.close_connection=True; return
        st,h,b=200,[],b''
        if p=='/set': h+=[('Set-Cookie',c) for c in SET]; ct,b='text/html',b'set'
        elif p=='/clear': h+=[('Set-Cookie',c.split('=')[0]+'=; Max-Age=0; Path=/'+('; Secure; SameSite=None' if 'Secure' in c else '')) for c in SET]; ct,b='text/html',b''
        elif p in PAGES: ct,b='text/html',PAGES[p].encode()
        elif p.startswith('/k/') and q.startswith('to='): st=302; h.append(('Location',q[3:])); ct=''
        else:
            kind=p[3:].split('-')[0]
            if q=='keep': h+=[('Set-Cookie',c) for c in SET]
            ct,b={'img':('image/png',png()),'bg':('image/png',png()),'css':('text/css',b'p{}'),'import':('text/css',b'p{}'),'script':('text/javascript',b'1'),'module':('text/javascript',b'1'),'es':('text/event-stream',b'data: x\n\n')}.get(kind,('text/plain',b'x'))
        if s.headers.get('Origin'): h+=[('Access-Control-Allow-Origin',s.headers['Origin']),('Access-Control-Allow-Credentials','true')]
        s.send_response(st); s.send_header('Content-Type',ct); s.send_header('Content-Length',str(len(b))); s.send_header('Cache-Control','no-store'); [s.send_header(*x) for x in h]; s.end_headers(); s.wfile.write(b)
class S6(http.server.ThreadingHTTPServer): daemon_threads=True
srv=S6(('127.0.0.1',0),H); P=srv.server_address[1]; threading.Thread(target=srv.serve_forever,daemon=True).start()
A,SA,B=(f'http://{h}:{P}' for h in ('a.localhost','s.a.localhost','b.localhost'))
def body(t,tag,q=''):
    u=lambda k:f'{t}/k/{k}-{tag}{q}'
    return f"""<p id=t>text</p><img src="{u('img')}"><link rel=stylesheet href="{u('css')}"><style>@import "{u('import')}"; @font-face{{font-family:F;src:url("{u('font')}")}} #t{{font-family:F;background:url("{u('bg')}")}}</style>
<script src="{u('script')}"></script><script type=module src="{u('module')}"></script><video src="{u('video')}"></video><audio src="{u('audio')}"></audio><video poster="{u('poster')}"></video>
<img crossorigin src="{u('imganon')}"><img crossorigin=use-credentials src="{u('imgcred')}"><link rel=preload as=image href="{u('preload')}"><object data="{u('object')}"></object>
<script>try{{new WebSocket("{u('ws')}".replace('http','ws'))}}catch(e){{}} new EventSource("{u('es')}"); new EventSource("{u('escred')}",{{withCredentials:true}}); fetch("{u('fetch')}").catch(()=>0); fetch("{u('fetchinc')}",{{credentials:'include'}}).catch(()=>0); fetch("{u('fetchnc')}",{{mode:'no-cors',credentials:'include'}}).catch(()=>0); navigator.sendBeacon("{u('beacon')}","x"); var x=new XMLHttpRequest(); x.open('GET',"{u('xhr')}"); x.send(); var y=new XMLHttpRequest(); y.open('GET',"{u('xhrcred')}"); y.withCredentials=true; y.send();</script>"""
s=cdp.Session('<p>x')
def go(u,t=1.2): s.call('Page.navigate',url=u); time.sleep(t)
def show(title,tag):
    print('==',title); seen={}
    for k,host,ck,site,mode,dest in LOG:
        if k.endswith('-'+tag): seen.setdefault((ck,site),[]).append(f"{k[:-len(tag)-1]}({mode}/{dest})")
    for (ck,site),ks in seen.items(): print(f"   [{ck or 'none sent'}] {site}: {' '.join(sorted(set(ks)))}")
    sys.stdout.flush()
for h in (A,SA,B): go(h+'/set',.4)
for title,tag,t in (('top page a, asked of a','aa',A),('top page a, asked of s.a','as',SA),('top page a, asked of b','ab',B)):
    PAGES['/p']=body(t,tag); LOG.clear(); go(A+'/p',3); show(title,tag)
PAGES['/f']='';
for title,tag,t in (('frame b in page a, asked of b','fbb',B),('frame b in page a, asked of a','fba',A)):
    PAGES['/f']=body(t,tag); PAGES['/p']=f'<iframe src="{B}/f"></iframe>'; LOG.clear(); go(A+'/p',3); show(title,tag)
PAGES['/f']=body(SA,'fss'); PAGES['/p']=f'<iframe src="{SA}/f"></iframe>'; LOG.clear(); go(A+'/p',3); show('frame s.a in page a, asked of s.a','fss')
PAGES['/f']=f'<iframe src="{A}/g"></iframe>'; PAGES['/g']=body(A,'aba'); PAGES['/p']=f'<iframe src="{B}/f"></iframe>'; LOG.clear(); go(A+'/p',3); show('frame a in frame b in page a, asked of a','aba')
PAGES['/p']=body(B,'rab',f'?to={A}/k/end-rab'); LOG.clear(); go(A+'/p',3); show('page a, asked of b, sent on to a (end: what a gets)','rab')
PAGES['/p']=''.join(f'<img src="{B}/k/img-r{i}?to={A}/k/end{i}-rr">' for i in range(1)); LOG.clear(); go(A+'/p',2); show('  the picture alone','rr')
PAGES['/f']=f'<iframe sandbox="allow-scripts" src="{A}/g"></iframe>'; PAGES['/g']=body(A,'sbx'); LOG.clear(); go(A+'/f',3); show('frame a sandboxed (no origin) in page a, asked of a','sbx')
print('== kept from the answer (cookies cleared, each kind answers with all five; what b has at its top after)')
for kind,html in (('img','<img src="%s">'),('css','<link rel=stylesheet href="%s">'),('script','<script src="%s"></script>'),('fetch','<script>fetch("%s",{credentials:"include"})</script>'),('video','<video src="%s"></video>')):
    for name,h in (('b',B),('s.a',SA)):
        go(h+'/clear',.4); PAGES['/p']=html%(f'{h}/k/{kind}-keep?keep'); go(A+'/p',1.2); LOG.clear(); go(h+'/k/top-k',.5); print('  ',kind,'of',name,'->',[l[2] for l in LOG][:1]); sys.stdout.flush()
s.close()
