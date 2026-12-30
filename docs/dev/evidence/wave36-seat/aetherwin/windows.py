"""New windows and tabs in Chromium: who may open one, where it comes, what it knows of its opener. Loopback alone: ../aetherpage/sealed.sh python3 windows.py w1.py; cdp.py is ../aetherrealm/cdp.py."""
import sys,os,time,threading,http.server,urllib.parse
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import cdp
PAGES={};LOG=[]
class H(http.server.BaseHTTPRequestHandler):
    def log_message(s,*a): pass
    def do(s,body=b''):
        u=urllib.parse.urlparse(s.path); h=s.headers
        if u.path=='/say': LOG.append('  says '+urllib.parse.unquote(u.query)); b=b''
        elif u.path=='/favicon.ico': b=b''
        else:
            if u.path.startswith('/n'): LOG.append('  %s %s cookies=%s origin=%s referer=%s site=%s user=%s%s'%(s.command,s.path,h.get('Cookie'),h.get('Origin'),(h.get('Referer') or '').replace(str(P),'P'),h.get('Sec-Fetch-Site'),h.get('Sec-Fetch-User'),(' body='+body.decode()) if body else ''))
            b=PAGES.get(u.path,"<title>t</title><script>navigator.sendBeacon('/say?'+encodeURIComponent('opener='+(opener?'yes':'null')+' name='+JSON.stringify(name)+' '+document.visibilityState+' referrer='+(document.referrer?'yes':'none')+' history='+history.length+' active='+navigator.userActivation.isActive))</script>new").encode()
        s.send_response(200); s.send_header('Content-Type','text/html'); s.send_header('Set-Cookie','q=1')
        s.send_header('Content-Length',str(len(b))); s.end_headers(); s.wfile.write(b)
    def do_GET(s): s.do()
    def do_POST(s): s.do(s.rfile.read(int(s.headers.get('Content-Length') or 0)))
srv=http.server.ThreadingHTTPServer(('127.0.0.1',0),H); P=srv.server_address[1]; threading.Thread(target=srv.serve_forever,daemon=True).start()
A,B=(f'http://{h}:{P}' for h in ('a.localhost','b.localhost'))
s=cdp.Session('<p>x'); s.call('Page.enable')
def tabs(): return [t for t in s.call('Target.getTargets')['targetInfos'] if t['type']=='page']
me=tabs()[0]['targetId']
for h in (A,B): 
    s.call('Network.setCookie',name='strict',value='1',url=h,sameSite='Strict'); s.call('Network.setCookie',name='lax',value='1',url=h,sameSite='Lax'); s.call('Network.setCookie',name='none',value='1',url=h)
def case(title,html,act,wait=.8):
    PAGES['/p']='<style>a,button,iframe{position:absolute;left:0;top:0;width:200px;height:60px;background:#ccc;border:0}</style><script>var out=[];function say(x){out.push(String(x))}addEventListener("message",e=>say("message "+e.data))</script>'+html
    s.call('Page.navigate',url=A+'/p'); time.sleep(.5); LOG.clear(); act(); time.sleep(wait)
    new=[t for t in tabs() if t['targetId']!=me]
    print('##',title); print('  new:',[(t['url'].replace(str(P),'P'),'opener' if t.get('openerId') else 'no openerId','can access' if t.get('canAccessOpener') else 'cannot') for t in new],'| this page:',s.eval("document.visibilityState+' '+location.pathname+' out='+out.join(' ; ')"))
    for l in LOG: print(l)
    for t in new: s.call('Target.closeTarget',targetId=t['targetId'])
    s.call('Target.activateTarget',targetId=me); time.sleep(.2); sys.stdout.flush()
def mouse(b='left',mods=0,n=1):
    def f():
        s.m('mousePressed',20,20,button=b,clickCount=1,modifiers=mods); s.m('mouseReleased',20,20,button=b,clickCount=1,modifiers=mods)
    return f
click=mouse()
def nothing(): pass
def enter(mods=0):
    def f():
        s.eval("document.querySelector('a').focus()"); a=dict(key='Enter',code='Enter',windowsVirtualKeyCode=13,modifiers=mods); s.call('Input.dispatchKeyEvent',type='keyDown',text='\r',**a); s.call('Input.dispatchKeyEvent',type='keyUp',**a)
    return f
exec(open(sys.argv[1]).read())
s.close()
