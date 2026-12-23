"""What a frame's request carries and what comes of its answer (Chromium). Two sites on loopback: a.localhost (the page) and b.localhost."""
import sys,os,time,json,threading,http.server
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import cdp
LOG=[]
class H(http.server.BaseHTTPRequestHandler):
    def log_message(s,*a): pass
    def do_GET(s):
        p=s.path.split('?')[0]; q=s.path.partition('?')[2]
        LOG.append((s.headers['Host'].split(':')[0],s.path,{k.lower():v for k,v in s.headers.items() if k.lower() in('cookie','origin','referer','sec-fetch-site','sec-fetch-mode','sec-fetch-dest','sec-fetch-user','upgrade-insecure-requests')}))
        h=[('Content-Type','text/html')]; st=200; b=b"<title>ok</title><body>ok<script>top.postMessage('ran '+location.href,'*')</script>"
        if p=='/page': b=PAGES[q].encode(); h+=EXTRA.get(q,[])
        elif p=='/set': h+=[('Set-Cookie',c) for c in ('strict=1; SameSite=Strict','lax=1; SameSite=Lax','none=1; SameSite=None; Secure','plain=1')]
        elif p=='/setpart': h+=[('Set-Cookie','part=1; SameSite=None; Secure; Partitioned')]
        elif p=='/go': st=302; h+=[('Location',q)]; b=b''
        elif p=='/deny': h+=[('X-Frame-Options','DENY')]
        elif p=='/same': h+=[('X-Frame-Options','SAMEORIGIN')]
        elif p=='/anc': h+=[('Content-Security-Policy',"frame-ancestors 'self'")]
        elif p=='/404': st=404
        elif p=='/204': st=204; b=b''
        elif p=='/text': h=[('Content-Type','text/plain')]
        elif p=='/dl': h=[('Content-Type','application/octet-stream')]
        elif p=='/hopimg': b=("<img src=\"http://a.localhost:%d/x?img\"><img src=\"http://b.localhost:%d/x?img\">"%(PORT,PORT)).encode()
        elif p=='/hoplink': b=b"<a id=l href=/x>l</a><script>l.click()</script>"
        elif p=='/hop': b=("<iframe src=\"http://a.localhost:%d/%s\"></iframe>"%(PORT,q)).encode()
        s.send_response(st)
        for k,v in h: s.send_header(k,v)
        s.send_header('Content-Length',str(len(b))); s.end_headers(); s.wfile.write(b)
PAGES={}; EXTRA={}
S=http.server.ThreadingHTTPServer(('127.0.0.1',0),H); PORT=S.server_address[1]; threading.Thread(target=S.serve_forever,daemon=True).start()
A,B=f'http://a.localhost:{PORT}',f'http://b.localhost:{PORT}'
s=cdp.Session('<p>x')
def nav(u): s.call('Page.navigate',url=u); time.sleep(.8)
def show(name,frames,csp=None,wait=1.2):
    PAGES['p']="<!doctype html><script>var L=[];onmessage=e=>L.push(e.data)</script>"+''.join(f"<iframe id=f{i} src='{u}' onload=\"L.push('load {i}')\"></iframe>" for i,u in enumerate(frames))
    EXTRA['p']=[('Content-Security-Policy',csp)] if csp else []
    LOG.clear(); nav(A+'/page?p'); time.sleep(wait)
    out=s.eval("L.join(' | ')+' || '+[...document.querySelectorAll('iframe')].map(f=>{var d;try{d=f.contentDocument&&f.contentDocument.URL}catch(e){d=e.name}var w;try{w=f.contentWindow.location.href}catch(e){w=e.name}return d+' '+w+' '+f.contentWindow.length}).join(' ; ')")
    print('==',name); print('  ',str(out).replace(str(PORT),'P'))
    for h,p,d in LOG:
        if not p.startswith('/page') and 'favicon' not in p: print('   >',h,p.replace(str(PORT),'P'),json.dumps(d).replace(str(PORT),'P'))
nav(B+'/set'); nav(A+'/set')
show('cookies: a frame of the same site and one of another',[A+'/x',B+'/x'])
show('cookies: through a redirect to the other site and back',[A+'/go?'+B+'/x',B+'/go?'+A+'/x'])
show('cookies: a frame of the page\'s site in one of another',[B+'/hop?x'])
show('cookies set in a frame of another site',[B+'/set'])
show('a partitioned cookie: set in the frame',[B+'/setpart']); show('  and then',[B+'/x'])
LOG.clear(); nav(B+'/x'); print('  at the top of b:',json.dumps(LOG[0][2]).replace(str(PORT),'P') if LOG else '')
show('X-Frame-Options and frame-ancestors, from another site',[B+'/deny',B+'/same',B+'/anc',B+'/x'])
show('  from the page\'s own',[A+'/deny',A+'/same',A+'/anc',A+'/x'])
show('  SAMEORIGIN and self, own site in another\'s frame',[B+'/hop?same',B+'/hop?anc'])
show('frame-src self',[B+'/x',A+'/x',A+'/go?'+B+'/x',B+'/go?'+A+'/x'],csp="frame-src 'self'")
show('kinds of answer',[B+'/404',B+'/204',B+'/text',B+'/dl','http://b.localhost:1/','file:///etc/hostname','data:text/html,<script>top.postMessage("data ran","*")</script>'])
show('images in a frame of another site: of the page\'s site and of its own',[B+'/hopimg'])
show('a link in a frame of another site, to its own',[B+'/hoplink'])
s.close()
