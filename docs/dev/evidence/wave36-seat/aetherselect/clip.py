"""When Chromium lets a page put text on the clipboard. All on loopback. Each row: what writeText() said, and what the clipboard holds (read by a page of an origin that was given the right to read)."""
import sys,os,time,threading,http.server,json
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import cdp
PAGES={}
class H(http.server.BaseHTTPRequestHandler):
    def log_message(s,*a): pass
    def do_GET(s):
        b=PAGES.get(s.path,'<p>x').encode(); s.send_response(200); s.send_header('Content-Type','text/html'); s.send_header('Content-Length',str(len(b))); s.end_headers(); s.wfile.write(b)
srv=http.server.ThreadingHTTPServer(('127.0.0.1',0),H); P=srv.server_address[1]; threading.Thread(target=srv.serve_forever,daemon=True).start()
A,B,R=(f'http://{h}:{P}' for h in ('a.localhost','b.localhost','reader.localhost'))
s=cdp.Session('<p>x')
W="<script>var out=[];function put(n,t){return navigator.clipboard.writeText(t).then(()=>say(n+' ok'),e=>say(n+' '+e.name))}function say(x){(top===self?out:null)?out.push(x):top.postMessage(x,'*')}addEventListener('message',e=>out.push(e.data))</script>"
def go(u): s.call('Page.navigate',url=u); time.sleep(.7)
def held():
    # another tab, of an origin that may read
    s.call('Browser.grantPermissions',origin=R,permissions=['clipboardReadWrite'])
    here=s.eval('location.href'); go(R+'/r'); s.click(5,5)
    r=s.call('Runtime.evaluate',expression="navigator.clipboard.readText().then(t=>t.length>60?t.length+' characters':t,e=>e.name)",awaitPromise=True,returnByValue=True); return r.get('result',{}).get('value')
def row(name,html,act,wait=.4):
    PAGES['/p']=W+html; go(A+'/p'); act(); time.sleep(wait); said=s.eval("out.join(', ')"); print(f'{name:62} | {said:40} | clipboard: {held()}',flush=True)
B1="<button style='position:absolute;left:0;top:0;width:100px;height:50px' onclick=\"%s\">b</button>"
row('no action of the person','<script>put("w","none")</script>',lambda:0)
row('in a click',B1%"put('w','click')",lambda:s.click(20,20))
row('in a key press','<body><script>onkeydown=()=>put("w","key")</script>',lambda:s.key('a'))
row('Escape is no action','<body><script>onkeydown=()=>put("w","escape")</script>',lambda:s.key('Escape'))
row('on the pointer moving','<body><script>onmousemove=()=>put("w","move")</script>',lambda:s.move(30,30))
for ms in (1000,4500,5500): row(f'{ms} ms after a click',B1%f"setTimeout(()=>put('w','after {ms}'),{ms})",lambda:s.click(20,20),ms/1000+.6)
row('twice for one click',B1%"put('1','first').then(()=>put('2','second'))",lambda:s.click(20,20))
n=1<<20
for k in (n,n+1,3*n): row(f'{k} characters',B1%f"put('w','x'.repeat({k}))",lambda:s.click(20,20),1)
row("execCommand('copy') in a click","<p id=q>picked words</p>"+B1.replace('top:0','top:100px')%"getSelection().selectAllChildren(q);out.push(document.execCommand('copy'))",lambda:s.click(20,120))
row("execCommand('copy') with no action","<p id=q>unpicked</p><script>getSelection().selectAllChildren(q);out.push(document.execCommand('copy'))</script>",lambda:0)
for name,attr,host in (('same origin','',A),('another origin','',B),("another origin, allow=clipboard-write","allow=clipboard-write",B),("another origin, sandbox with scripts, allow","sandbox=allow-scripts allow=clipboard-write",B)):
    PAGES['/f']=W+B1%"put('f','from the frame')"
    row('frame of '+name+', clicked in it',f"<iframe {attr} src='{host}/f' style='position:absolute;left:0;top:100px;border:0;width:200px;height:100px'></iframe>",lambda:s.click(20,120))
PAGES['/f']=W
row('the page, 1 s after a click in it, the focus in a frame since',"<iframe src='"+A+"/f' style='position:absolute;left:0;top:100px;border:0;width:200px;height:100px'></iframe>"+B1%"setTimeout(()=>put('w','unfocused page'),1000)",lambda:(s.click(20,20),s.click(50,150)),1.6)
PAGES['/f']=W+"<script>onmessage=()=>put('f','frame without its own click')</script>"
row('frame of the page\'s origin, the click in the page',"<iframe id=i src='"+A+"/f'></iframe>"+(B1%"i.contentWindow.postMessage(1,'*')").replace('top:0','top:300px'),lambda:s.click(20,320))
def background():
    s.click(20,20); t=s.call('Target.createTarget',url=R+'/r'); time.sleep(1.6); out['t']=t['targetId']
out={}
row('1 s after a click, another tab in front since',B1%"setTimeout(()=>put('w',document.visibilityState+' '+document.hasFocus()),1000)",background,.2)
if out.get('t'): s.call('Target.closeTarget',targetId=out['t'])
row('readText() in a click',B1%"navigator.clipboard.readText().then(t=>out.push('read '+t),e=>out.push(e.name))",lambda:s.click(20,20))
s.close()
