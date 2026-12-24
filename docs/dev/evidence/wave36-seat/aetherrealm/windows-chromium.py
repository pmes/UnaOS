"""What Chromium shows a page of a frame of another origin and the frame of the page; who may navigate whom. Loopback only."""
import html,sys,os,time,threading,http.server
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from cdp import Session
LOOK="""function look(w) { var o = [];
for (var k of ['window', 'self', 'frames', 'location', 'closed', 'length', 'top', 'opener', 'parent', 'postMessage', 'close', 'focus', 'blur']) o.push(typeof w[k]);
for (var f of [() => w.document, () => w.secret, () => w.localStorage, () => w.fetch, () => w.location.href, () => w.location.hash = 'x', () => w.secret = 1, () => Object.getOwnPropertyDescriptor(w, 'document'),
() => Object.defineProperty(w, 'x', { value: 1 }), () => delete w.x, () => w.eval, () => w.name, () => w.constructor])
try { f(); o.push('OPEN ' + f) } catch (x) { o.push(x.name === 'SecurityError' ? '' : x.name) }
var t=(g)=>{try{return String(g())}catch(x){return x.name}};
o.push(w.then === undefined, Object.getPrototypeOf(w) === null, Object.keys(w).join(), t(()=>'document' in w), 'top' in w, Object.prototype.toString.call(w), t(()=>Object.getOwnPropertyNames(w).join('+')));
return o.join() }"""
fr=html.escape("<iframe></iframe><script>var secret = 2; %s parent.postMessage(look(parent), '*')</script>"%LOOK)
s=Session("<!doctype html><script>var secret=1,hit=[]; onmessage=e=>hit.push(e.data); %s</script><iframe id=i sandbox=allow-scripts srcdoc=\"%s\"></iframe>"%(LOOK,fr))
print('page as frame sees it |',s.eval("hit.join()")); print('frame as page sees it |',s.eval("look(i.contentWindow)"))
print('ties |',s.eval("[i.contentWindow === frames[0], i.contentWindow.top === window, i.contentWindow.parent === window, i.contentWindow.length, i.contentWindow[0].parent === i.contentWindow].join()"))
print('gone |',s.eval("var w = i.contentWindow; i.remove(); [w.closed, w.length, w.parent, w.top, w.postMessage('x', '*')].join()")); s.close()
class H(http.server.BaseHTTPRequestHandler):
    P={'/':"<script>parent.postMessage('first','*')</script>",'/two':"<script>parent.postMessage('second '+location.pathname,'*')</script>",'/self':"<script>location='/two'</script>",
       '/up':"<script>try{top.location='/taken'}catch(x){top.postMessage(x.name,'*')}</script>",'/open':"<script>try{open('/taken','_top')}catch(x){top.postMessage(x.name,'*')}</script>",'/beside':"<script>try{parent.frames[0].location.replace('/two')}catch(x){top.postMessage(x.name,'*')}</script>",
       '/blank':"<script>if(!name){name='x';location='about:blank'}</script>",'/taken':"taken"}
    def do_GET(s):
        b=s.P.get(s.path,'').encode(); s.send_response(200); s.send_header('Content-Type','text/html'); s.send_header('Content-Length',str(len(b))); s.end_headers(); s.wfile.write(b)
    def log_message(s,*a): pass
v=http.server.ThreadingHTTPServer(('127.0.0.1',0),H); threading.Thread(target=v.serve_forever,daemon=True).start(); U='http://127.0.0.1:%d'%v.server_port
hear="<!doctype html><script>var hit=[]; onmessage=e=>hit.push(e.data)</script>"
s=Session(hear+f"<iframe id=i src='{U}/'></iframe>"); time.sleep(.5); s.eval(f"i.contentWindow.location='{U}/two'"); time.sleep(.5); s.eval(f"i.contentWindow.location.replace('{U}/self')"); time.sleep(.5); print('by the page |',s.eval("hit.join('|')"))
print('javascript: |',s.eval("try{i.contentWindow.location='javascript:parent.hit.push(1)'; 'no throw'}catch(x){x.name}"),'| bad |',s.eval("try{i.contentWindow.location='http://['; 'no throw'}catch(x){x.name}")); s.close()
for p in ['up','open']:
    for a in ['',"sandbox='allow-scripts allow-same-origin'","sandbox='allow-scripts allow-top-navigation'"]:
        s=Session(hear+f"<iframe {a} src='{U}/{p}'></iframe>"); time.sleep(.7); print(p,a or 'plain','|',s.eval("location.href.startsWith('file') ? 'stays '+hit.join() : 'gone to '+location.pathname")); s.close()
s=Session(hear+f"<iframe src='{U}/'></iframe><iframe src='{U}/beside'></iframe>"); time.sleep(.7); print('beside |',s.eval("hit.join()")); s.close()
s=Session(hear+f"<iframe id=i src='{U}/blank'></iframe>"); time.sleep(.7); print('about:blank by the frame |',s.eval("String(i.contentDocument)")); s.eval("i.contentWindow.location='about:blank'"); time.sleep(.5); print('by the page |',s.eval("i.contentDocument&&i.contentDocument.URL+i.contentWindow.origin")); s.close()
