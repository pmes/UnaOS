"""What a page is told when another tab comes in front of it, and how its timers run then. Real tabs, all on loopback."""
import sys,os,time,threading,http.server
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import cdp
PAGES={}
class H(http.server.BaseHTTPRequestHandler):
    def log_message(s,*a): pass
    def do_GET(s):
        b=PAGES.get(s.path,'<p>x').encode(); s.send_response(200); s.send_header('Content-Type','text/html'); s.send_header('Content-Length',str(len(b))); s.end_headers(); s.wfile.write(b)
srv=http.server.ThreadingHTTPServer(('127.0.0.1',0),H); P=srv.server_address[1]; threading.Thread(target=srv.serve_forever,daemon=True).start()
A,B,R=(f'http://{h}:{P}' for h in ('a.localhost','b.localhost','reader.localhost'))
s=cdp.Session('<p>x'); s.call('Browser.grantPermissions',origin=R,permissions=['clipboardReadWrite','clipboardSanitizedWrite'])
def go(u): s.call('Page.navigate',url=u); time.sleep(.5)
def prom(e): r=s.call('Runtime.evaluate',expression=e,awaitPromise=True,returnByValue=True); return r.get('result',{}).get('value')
def seed(): go(R+'/r'); s.click(5,5); prom("navigator.clipboard.writeText('before')")
def held(): go(R+'/r'); s.click(5,5); return prom("navigator.clipboard.readText().then(t=>t.length>60?t.length+' characters':t,e=>e.name)")

out={}
me=[t for t in s.call('Target.getTargets')['targetInfos'] if t['type']=='page'][0]['targetId']
def behind(): out['t']=s.call('Target.createTarget',url=R+'/r')['targetId']; time.sleep(.8)
def again(): s.call('Target.activateTarget',targetId=me); time.sleep(.6); s.call('Target.closeTarget',targetId=out.pop('t'))
W="""<script>var out=[];function say(x){top===self?out.push(x):top.postMessage(String(x),'*')}addEventListener('message',e=>{if(typeof e.data=='string')out.push(e.data)})
var st=()=>document.visibilityState+'/'+document.hidden+'/'+document.hasFocus();
document.addEventListener('visibilitychange',e=>say('visibilitychange@'+(e.target===document?'document':'?')+' '+[e.isTrusted,e.bubbles,e.cancelable]+' '+st()));
addEventListener('visibilitychange',()=>say('on window'));for(const t of ['blur','focus','pagehide','freeze'])addEventListener(t,()=>say(t+' '+st()));</script>"""
def page(html,wait=.5): PAGES['/p']=W+html; s.call('Page.navigate',url=A+'/p'); time.sleep(wait)
def got(): return s.eval("out.splice(0).join(' | ')")
page('<p>x'); s.click(20,20); print('at first:',s.eval('st()'),'|',got())
behind(); print('another tab opened in front:',got(),'|| now',s.eval('st()')); again(); print('in front again:',got(),'|| now',s.eval('st()'))
PAGES['/f']=W+'<p>frame'
for n,h in (("the page's origin",A),('another origin',B)):
    page(f"<iframe src='{h}/f'></iframe>",.8); got(); behind(); print('with a frame of '+n+':',got()); again(); print('   again:',got())
page("<iframe id=i style='display:none' src='"+A+"/f'></iframe>"); print("a frame that is not displayed:",s.eval("i.contentDocument.visibilityState")); print('a document in no window:',s.eval("var d=document.implementation.createHTMLDocument();d.visibilityState+' '+d.hidden"))
page("<script>var raf=0,iv=[],to=[];(function f(){raf++;requestAnimationFrame(f)})();var l=performance.now();setInterval(()=>{var n=performance.now();iv.push(Math.round(n-l));l=n},100);var m=performance.now();(function g(){setTimeout(()=>{var n=performance.now();to.push(Math.round(n-m));m=n;g()},20)})()</script>")
time.sleep(1); print('in front, 1 s: rAF',s.eval('raf'),'| interval of 100:',s.eval('iv.slice(-5).join()'),'| chain of 20:',s.eval('to.slice(-5).join()'))
behind(); time.sleep(.5); s.eval('raf=0;iv.length=to.length=0;1'); time.sleep(6); print('behind, 6 s: rAF',s.eval('raf'),'| interval of 100:',s.eval('iv.join()'),'| chain of 20:',s.eval('to.join()'))
again(); s.eval('raf=0;iv.length=to.length=0;1'); time.sleep(1); print('in front again, 1 s: rAF',s.eval('raf'),'| interval:',s.eval('iv.slice(0,6).join()'))
page("<script>onclick=()=>{setTimeout(()=>{navigator.clipboard.writeText('x').then(()=>say('wrote'),e=>say(e.name+': '+e.message));document.body.requestFullscreen().then(()=>say('full'),e=>say('full '+e.name));},1500)}</script>"); s.click(20,20); got(); behind(); time.sleep(1.6); print('behind, 1.5 s after a click, writeText and requestFullscreen:',got()); again()
page('<p>x'); got(); PAGES['/q']=W+'<p>next'; s.eval("addEventListener('pagehide',()=>localStorage.x=(localStorage.x||'')+' pagehide:'+document.visibilityState);document.addEventListener('visibilitychange',()=>localStorage.x=(localStorage.x||'')+' visibilitychange:'+document.visibilityState);1"); s.call('Page.navigate',url=A+'/q'); time.sleep(.6); print('when the page is left:',s.eval('localStorage.x'))
s.eval("say('opened '+st());1"); print('a page as it loads in front:',got())
u=s.call('Target.createTarget',url=A+'/q',background=True)['targetId']; time.sleep(.8); print('(a tab opened behind this one exists; this page heard:',got() or 'nothing',')')
s.close()
