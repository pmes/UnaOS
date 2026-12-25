"""The focus and execCommand('copy'): which document may, when the focus is elsewhere. What execCommand('copy') does in Chromium, and when a press counts as the person's action. Real events, all on loopback.
Before each row the clipboard holds "before". Each row: what the page said | what the clipboard holds after."""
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
W="""<style>body{margin:0}</style><script>var out=[];function say(x){top===self?out.push(x):top.postMessage(String(x),'*')}addEventListener('message',e=>{if(typeof e.data=='string')out.push(e.data)})
function cp(){try{return document.execCommand('copy')}catch(e){return e.name}}
function put(n){return navigator.clipboard.writeText(n).then(()=>say(n+' ok'),e=>say(n+' '+e.name))}
function sel(e){getSelection().selectAllChildren(e)}
function hear(){for(const t of ['copy','cut','beforeinput','input','select','selectionchange'])document.addEventListener(t,e=>{if(t=='copy'||t=='cut')say(t+'@'+(e.target.id||e.target.nodeName)+' '+[e.isTrusted,e.bubbles,e.cancelable,e.composed,[...e.clipboardData.types].join('+')])})}</script>"""
BT="<button id=b style='position:absolute;left:0;top:100px;width:100px;height:50px' %s>b</button>"
def b(js,ev='onclick'): return BT%(ev+'="'+js+'"')
CL=lambda:s.click(20,120)
def row(name,html,act=CL,wait=.3,read=True):
    seed(); PAGES['/p']=W+html; go(A+'/p'); act(); time.sleep(wait); said=s.eval("out.join(', ')"); print(f'{name:58} | {said} | {held() if read else "-"}',flush=True)
Q="<p id=q>picked words</p>"
FR="<iframe id=i %s src='%s/f' style='position:absolute;left:0;top:0;border:0;width:300px;height:200px'></iframe>"
LOW=lambda h:(FR%('',h)).replace('top:0;','top:200px;')
PAGES['/f']=W+"<p id=q>of the frame</p>"
G="var w=i.contentWindow,d=w.document;w.getSelection().selectAllChildren(d.getElementById('q'));"
row("the page, 1 s after its click, the focus in its own origin's frame since",Q+LOW(A)+b("setTimeout(()=>{sel(q);say(document.hasFocus()+' '+cp())},1000)"),lambda:(s.click(20,120),s.click(50,350)),1.4)
row("the page, 1 s after its click, the focus in another origin's frame since",Q+LOW(B)+b("setTimeout(()=>{sel(q);say(document.hasFocus()+' '+cp())},1000)"),lambda:(s.click(20,120),s.click(50,350)),1.4)
row("the page alone, never clicked, the click in another origin's frame",Q+LOW(B)+"<script>setTimeout(()=>{sel(q);say(navigator.userActivation.isActive+' '+cp())},1600)</script>",lambda:s.click(50,350),1.8)
row("a page copies in its frame after focus()",LOW(A)+b(G+"w.focus();say(d.hasFocus()+' '+d.execCommand('copy'))"))
row("a page copies in its frame, a field of it focused",LOW(A)+b(G+"var t=d.createElement('textarea');t.value='field there';d.body.appendChild(t);t.focus();t.select();say(d.hasFocus()+' '+d.execCommand('copy'))"))
PAGES['/f']=W+b("var p=parent;p.getSelection().selectAllChildren(p.document.getElementById('q'));say(p.document.hasFocus()+' '+p.document.execCommand('copy'))")
row("a frame copies in the page around it, click in the frame",(FR%('',A)).replace('height:200px','height:160px')+"<p id=q style='margin-top:300px'>picked words</p>")
out={}
def background():
    s.click(20,120); t=s.call('Target.createTarget',url=R+'/r'); time.sleep(1.6); out['t']=t['targetId']
row('1 s after the click, another tab in front since',Q+b("setTimeout(()=>{sel(q);say(document.visibilityState+' '+document.hasFocus()+' '+cp())},1000)"),background,.3)
if out.get('t'): s.call('Target.closeTarget',targetId=out['t'])
row('in a promise of the click, after a fetch',Q+b("fetch('/x').then(()=>{sel(q);say(cp())})"))
row('3 MB selected',b(TA2+"t.select();say(cp())") if 0 else b("var t=document.createElement('textarea');t.value='x'.repeat(3<<20);document.body.appendChild(t);t.select();say(cp())"),CL,1)
s.close()
