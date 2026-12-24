"""What a page that counts as public may ask of this computer, by kind of request (Chromium's own override of the address space; everything is on loopback)."""
import sys,os,time,threading,http.server,subprocess,base64,hashlib
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import cdp
HITS=[];PAGE='';FRAME=''
def serve(name,redirect=None):
    class H(http.server.BaseHTTPRequestHandler):
        protocol_version='HTTP/1.1'
        def log_message(s,*a): pass
        def do_POST(s): s.rfile.read(int(s.headers.get('Content-Length') or 0)); s.do_GET()
        def do_OPTIONS(s): HITS.append((name,'OPTIONS '+s.path)); s.send_response(204); s.send_header('Access-Control-Allow-Origin','*'); s.send_header('Access-Control-Allow-Private-Network','true'); s.send_header('Access-Control-Allow-Local-Network','true'); s.end_headers()
        def do_GET(s):
            p=s.path
            if p not in('/favicon.ico','/p','/f'): HITS.append((name,p))
            if s.headers.get('Upgrade','').lower()=='websocket':
                k=base64.b64encode(hashlib.sha1((s.headers['Sec-WebSocket-Key']+'258EAFA5-E914-47DA-95CA-C5AB0DC85B11').encode()).digest()).decode()
                s.wfile.write(f'HTTP/1.1 101 x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {k}\r\n\r\n'.encode()); s.close_connection=True; return
            if redirect and p.startswith('/to'):
                s.send_response(302); s.send_header('Location',f'http://b.localhost:{redirect}/after{p[3:]}'); s.send_header('Access-Control-Allow-Origin','*'); s.send_header('Content-Length','0'); s.end_headers(); return
            t='text/html' if p in('/p','/f','/object','/embed') else 'text/css' if 'css' in p or 'import' in p else 'text/javascript' if 'script' in p or 'module' in p else 'text/event-stream' if p=='/es' else 'text/plain'
            b=(PAGE if p=='/p' else FRAME if p=='/f' else '').encode()
            s.send_response(200); s.send_header('Content-Type',t); s.send_header('Access-Control-Allow-Origin','*'); s.send_header('Content-Length',str(len(b))); s.end_headers(); s.wfile.write(b)
    v=http.server.ThreadingHTTPServer(('127.0.0.1',0),H); v.daemon_threads=True; threading.Thread(target=v.serve_forever,daemon=True).start(); return v.server_address[1]
Q=serve('local'); P=serve('page',Q); T=serve('page2')
KINDS=('img','css','import','font','bg','script','module','video','audio','ws','es','fetch','fetchnc','xhr','beacon','object','preload','worker')
def body(t,pre=''):
    u=lambda k:f'{t}/{pre}{k}'
    return f"""<p id=t>x</p><img src="{u('img')}"><link rel=stylesheet href="{u('css')}"><style>@import "{u('import')}";@font-face{{font-family:F;src:url("{u('font')}")}}#t{{font-family:F;background:url("{u('bg')}")}}</style><script src="{u('script')}"></script><script type=module src="{u('module')}"></script><video src="{u('video')}"></video><audio src="{u('audio')}"></audio><object data="{u('object')}"></object><link rel=preload as=image href="{u('preload')}"><script>try{{new WebSocket("{u('ws')}".replace('http','ws'))}}catch(e){{}} new EventSource("{u('es')}");fetch("{u('fetch')}").catch(()=>0);fetch("{u('fetchnc')}",{{mode:'no-cors'}}).catch(()=>0);navigator.sendBeacon("{u('beacon')}",'x');var x=new XMLHttpRequest();x.open('GET',"{u('xhr')}");x.send()</script>"""
real=subprocess.Popen
def run(title,flags,page,frame=''):
    global PAGE,FRAME
    PAGE,FRAME=page,frame; HITS.clear()
    subprocess.Popen=lambda a,**k: real(a[:1]+flags+a[1:],**k); s=cdp.Session('<p>x'); subprocess.Popen=real
    s.call('Page.navigate',url=f'http://a.localhost:{P}/p'); time.sleep(3); s.close()
    got=sorted({h[1].lstrip('/').replace('after-','') for h in HITS if h[0]=='local'}); names=set(g.split(' ')[-1].lstrip('/') for g in got)
    print(f'{title}\n   reached: {" ".join(got) or "nothing"}\n   not: {" ".join(k for k in KINDS if k not in names) or "-"}',flush=True)
L=f'http://b.localhost:{Q}'; pub=[f'--ip-address-space-overrides=127.0.0.1:{P}=public']; prv=[f'--ip-address-space-overrides=127.0.0.1:{P}=private']; both=[f'--ip-address-space-overrides=127.0.0.1:{P}=public,127.0.0.1:{Q}=private']
run('as it is: a page on this computer',[],body(L))
run('a public page, asking this computer',pub,body(L))
run('a public page, asking a private network',both,body(L))
run('a page on a private network, asking this computer',prv,body(L))
run('a public page, by a public address that sends it on',pub,body(f'http://a.localhost:{P}','to-'))
run('a frame of this computer in a page of this computer',[],f'<iframe src="http://a.localhost:{P}/f"></iframe>',body(L))
print(real(['google-chrome','--version'],stdout=-1,text=True).communicate()[0].strip())
