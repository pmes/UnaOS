"""Which cookies Chromium sends with a navigation, by who caused it, and for a top page that its own policy sandboxes. Loopback only.
Sites: a.localhost (the page), s.a.localhost (its site), b.localhost (another site)."""
import sys,os,time,threading,http.server
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import cdp
LOG=[]; PAGES={}; CSP={}
SET=('strict=1; SameSite=Strict; Path=/','lax=1; SameSite=Lax; Path=/','none=1; SameSite=None; Secure; Path=/','plain=1; Path=/')
class H(http.server.BaseHTTPRequestHandler):
    protocol_version='HTTP/1.1'
    def log_message(s,*a): pass
    def do_POST(s): s.rfile.read(int(s.headers.get('Content-Length') or 0)); s.do_GET()
    def do_GET(s):
        host=s.headers['Host'].split(':')[0]; p,_,q=s.path.partition('?')
        LOG.append((s.command,p,host,' '.join(sorted(c.split('=')[0] for c in s.headers.get('Cookie','').split('; ') if c)),s.headers.get('Sec-Fetch-Site','-')))
        st,h=200,[]; b=PAGES.get(p,'<p>end').encode()
        if p=='/set': h=[('Set-Cookie',c) for c in SET]
        if p in CSP: h.append(('Content-Security-Policy',CSP[p]))
        if q.startswith('to='): st=302; h.append(('Location',q[3:]))
        s.send_response(st); s.send_header('Content-Type','text/html'); s.send_header('Content-Length',str(len(b))); s.send_header('Cache-Control','no-store'); [s.send_header(*x) for x in h]; s.end_headers(); s.wfile.write(b)
class S(http.server.ThreadingHTTPServer): daemon_threads=True
srv=S(('127.0.0.1',0),H); P=srv.server_address[1]; threading.Thread(target=srv.serve_forever,daemon=True).start()
A,SA,B=(f'http://{h}:{P}' for h in ('a.localhost','s.a.localhost','b.localhost'))
s=cdp.Session('<p>x')
def go(u,t=.5): s.call('Page.navigate',url=u); time.sleep(t)
def end(): return [f"{m} {h} [{c or 'none sent'}] {site}" for m,p,h,c,site in LOG if p in('/end','/hop')]
fresh=time.time()
for h in (A,SA,B): go(h+'/set')
def run():
    go(B+'/end'); print('typed:',end())
    for name,t in (('its own origin',A),('its site',SA),('another site',B)):
        for kind,html in (('link','<a id=x style="position:absolute;left:0;top:0;width:90px;height:90px" href="%s/end">x</a>'),
                          ('form GET','<form action="%s/end"><button style="position:absolute;left:0;top:0;width:90px;height:90px">x</button></form>'),
                          ('form POST','<form method=post action="%s/end"><button style="position:absolute;left:0;top:0;width:90px;height:90px">x</button></form>'),
                          ('script','<div style="position:absolute;left:0;top:0;width:90px;height:90px" onclick="location=\'%s/end\'">x</div>')):
            PAGES['/p']=html%t; go(A+'/p'); LOG.clear(); s.click(20,20); time.sleep(.6); print(f'a page, {kind} to {name}:',end())
    PAGES['/p']=f'<a style="position:absolute;left:0;top:0;width:90px;height:90px" href="{B}/hop?to={A}/end">x</a>'; go(A+'/p'); LOG.clear(); s.click(20,20); time.sleep(.8); print('a page, link to another site that sends it on to the page\'s own:',end())
    go(B+'/hop?to='+A+'/end'); print('typed, of another site, sent on:',end()[-2:])
    LOG.clear(); PAGES['/p']=f'<a style="position:absolute;left:0;top:0;width:90px;height:90px" href="{B}/end">x</a>'; go(A+'/p'); s.click(20,20); time.sleep(.6); LOG.clear(); s.call('Page.reload'); time.sleep(.6); print('then reloaded by the person:',end())
run(); print('== unmarked cookies older than two minutes'); sys.stdout.flush()
time.sleep(max(0,125-(time.time()-fresh))); PAGES['/p']=f'<form method=post action="{B}/end"><button style="position:absolute;left:0;top:0;width:90px;height:90px">x</button></form>'; go(A+'/p'); LOG.clear(); s.click(20,20); time.sleep(.6); print('a page, form POST to another site:',end())
print('== a top page whose own policy sandboxes it (no origin), asking its own address')
CSP['/box']='sandbox allow-scripts'; PAGES['/box']=f'<img src="{A}/k-img"><link rel=stylesheet href="{A}/k-css"><script src="{A}/k-script"></script><script>fetch("{A}/k-fetch",{{mode:"no-cors",credentials:"include"}}).catch(()=>0)</script>'
LOG.clear(); go(A+'/box',1); print([(p,c or 'none sent',site) for m,p,h,c,site in LOG if p.startswith('/k-')])
s.close()
