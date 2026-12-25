"""What a field with the focus is told when another tab comes in front of it, and how its timers run then. Real tabs, all on loopback."""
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
HE="<script>for(const t of ['focus','blur','focusin','focusout','change'])f.addEventListener(t,()=>say(t+'@f '+document.visibilityState+' '+document.hasFocus()+' '+(document.activeElement.id||'-')))</script>"
page("<input id=f style='position:absolute;left:0;top:0;width:100px;height:30px'>"+HE); s.click(20,15); s.key('a'); got(); behind(); print('a field that was typed in, the tab goes behind:',got()); again(); print('   again:',got(),'| active:',s.eval('document.activeElement.id'))
PAGES['/f']=W+"<input id=f style='position:absolute;left:0;top:0;width:100px;height:30px'>"+HE
for n,h in (("the page's origin",A),('another origin',B)):
    page(f"<iframe style='position:absolute;left:0;top:0;border:0' src='{h}/f'></iframe>",.8); s.click(20,15); got(); behind(); print('the focus in a field of a frame of '+n+':',got()); again(); print('   again:',got())
s.close()
