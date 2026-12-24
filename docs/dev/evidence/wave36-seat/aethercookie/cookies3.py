"""The other ways a page can cause a navigation, Back and reload among them, and the cookies each is sent with (Chromium, loopback, real clicks).
Sites: a.localhost (the page), b.localhost (another site)."""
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
        host=s.headers['Host'].split(':')[0]; p=s.path.partition('?')[0]
        LOG.append((s.command,p,host,' '.join(sorted(c.split('=')[0] for c in s.headers.get('Cookie','').split('; ') if c)),s.headers.get('Sec-Fetch-Site','-'),s.headers.get('Sec-Fetch-Dest','-')))
        b=PAGES.get(p,'<p>end').encode(); h=[('Set-Cookie',c) for c in SET] if p=='/set' else []
        if p in CSP: h.append(('Content-Security-Policy',CSP[p]))
        s.send_response(200); s.send_header('Content-Type','text/html'); s.send_header('Content-Length',str(len(b))); s.send_header('Cache-Control','no-store'); [s.send_header(*x) for x in h]; s.end_headers(); s.wfile.write(b)
class S(http.server.ThreadingHTTPServer): daemon_threads=True
srv=S(('127.0.0.1',0),H); P=srv.server_address[1]; threading.Thread(target=srv.serve_forever,daemon=True).start()
A,B=(f'http://{h}:{P}' for h in ('a.localhost','b.localhost'))
s=cdp.Session('<p>x')
def go(u,t=.5): s.call('Page.navigate',url=u); time.sleep(t)
def end(p='/end'): return [f"{m} {h} [{c or 'none sent'}] {site} {d}" for m,q,h,c,site,d in LOG if q==p]
AT='style="position:absolute;left:0;top:0;width:90px;height:90px"'
def one(name,html,click=True,p='/end',csp=None):
    PAGES['/p']=html; CSP.clear()
    if csp: CSP['/p']=csp
    LOG.clear(); go(A+'/p',.7)
    if click: s.click(20,20); time.sleep(.8)
    print(name+':',end(p)); sys.stdout.flush()
for h in (A,B): go(h+'/set')
one('window.open of another site',f'<div {AT} onclick="window.open(\'{B}/end\')">x</div>')
one('link target=_blank',f'<a {AT} target=_blank href="{B}/end">x</a>')
one('link target=_blank with opener',f'<a {AT} target=_blank rel=opener href="{B}/end">x</a>')
one('form POST target=_blank',f'<form method=post target=_blank action="{B}/end"><button {AT}>x</button></form>')
one('form GET target=_top',f'<form target=_top action="{B}/end"><button {AT}>x</button></form>')
one('form.submit() by script, POST',f'<form id=f method=post action="{B}/end"></form><div {AT} onclick="f.submit()">x</div>')
one('meta refresh',f'<meta http-equiv=refresh content="0;url={B}/end">',False)
one('meta refresh to its own site',f'<meta http-equiv=refresh content="0;url={A}/end">',False)
one('location.replace',f'<div {AT} onclick="location.replace(\'{B}/end\')">x</div>')
PAGES['/f']=f'<div {AT} onclick="top.location=\'{B}/end\'">x</div>'
one('a frame of its own origin moves the top to another site',f'<iframe style="border:0;position:absolute;left:0;top:0" src="{A}/f"></iframe>')
PAGES['/f']=f'<div {AT} onclick="top.location=\'{A}/end\'">x</div>'
one('a frame of another site moves the top to the page\'s own site',f'<iframe style="border:0;position:absolute;left:0;top:0" src="{B}/f"></iframe>')
PAGES['/f']=f'<div {AT} onclick="top.location=\'{B}/end\'">x</div>'
one('a frame of another site moves the top to the frame\'s site',f'<iframe style="border:0;position:absolute;left:0;top:0" src="{B}/f"></iframe>')
PAGES['/f']=f'<a {AT} target=_top href="{A}/end">x</a>'
one('a sandboxed frame of its own address, link target=_top to the page\'s site',f'<iframe sandbox="allow-scripts allow-top-navigation" style="border:0;position:absolute;left:0;top:0" src="{A}/f"></iframe>')
one('a page its own policy sandboxes, link to its own address',f'<a {AT} href="{A}/end">x</a>',csp='sandbox allow-scripts allow-top-navigation')
# Back, forward, reload: an entry of b reached by a link of a, and one typed.
def reach_by_link():
    PAGES['/p']=f'<a {AT} href="{B}/end">x</a>'; CSP.clear(); go(A+'/p'); s.click(20,20); time.sleep(.8)
PAGES['/end']='<p>end'; PAGES['/on']=f'<div {AT} onclick="history.back()">x</div>'
s.call('Page.setBypassCSP',enabled=False)
reach_by_link(); go(B+'/on'); LOG.clear(); s.click(20,20); time.sleep(.8); print('history.back() by a page of b, to an entry of b reached by a link of a:',end())
reach_by_link(); go(A+'/on'); LOG.clear(); h=s.call('Page.getNavigationHistory'); s.call('Page.navigateToHistoryEntry',entryId=h['entries'][h['currentIndex']-1]['id']); time.sleep(.8); print('Back by the person, to an entry of b reached by a link of a:',end())
go(B+'/end'); go(A+'/on'); LOG.clear(); s.click(20,20); time.sleep(.8); print('history.back() by a page of a, to an entry of b that was typed:',end())
PAGES['/end']=f'<div {AT} onclick="location.reload()">x</div>'
reach_by_link(); LOG.clear(); s.click(20,20); time.sleep(.8); print('location.reload() in b, reached by a link of a:',end())
PAGES['/end']=f'<div {AT} onclick="location=location.href">x</div>'
reach_by_link(); LOG.clear(); s.click(20,20); time.sleep(.8); print('location=location.href in b, reached by a link of a:',end())
PAGES['/end']=f'<a {AT} href="{B}/end">x</a>'
reach_by_link(); LOG.clear(); s.click(20,20); time.sleep(.8); print('then a link of b to itself:',end()); LOG.clear(); s.call('Page.reload'); time.sleep(.6); print('  and that reloaded by the person:',end())
go(B+'/end'); LOG.clear(); s.call('Page.reload'); time.sleep(.6); print('typed, then reloaded by the person:',end())
s.close()
