"""A field select()ed and not focused, and execCommand('copy'): which document may, when the focus is elsewhere. What execCommand('copy') does in Chromium, and when a press counts as the person's action. Real events, all on loopback.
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
AE="say((document.activeElement.id||document.activeElement.nodeName)+' '+cp())"
F="<input id=f value='abcdef'><input id=g value='second'>"
row('select() alone',F+b("f.select();"+AE))
row('setSelectionRange() alone',F+b("f.setSelectionRange(1,3);"+AE))
row('selectionStart and End set alone',F+b("f.selectionStart=1;f.selectionEnd=3;"+AE))
row('g focused, then setSelectionRange() on f',F+b("g.focus();g.select();f.setSelectionRange(1,3);"+AE))
row('select() of f, then text picked outside it',Q+F+b("f.select();sel(q);"+AE))
row('text picked, then select() of f',Q+F+b("sel(q);f.select();"+AE))
row('select() of f, then blur()',F+b("f.select();f.blur();"+AE))
row('select() with no click before',F+"<script>onload=()=>{f.select();"+AE+"}</script>",lambda:0)
row('contenteditable focused, part of it picked',"<div id=h contenteditable>edit <b>me</b></div>"+b("h.focus();sel(h);"+AE))
s.close()
