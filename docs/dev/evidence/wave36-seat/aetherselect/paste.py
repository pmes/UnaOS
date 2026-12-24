"""The paste, copy and cut events by real keys, and a later change of allow. All on loopback. Each row: what writeText() said, and what the clipboard holds (read by a page of an origin that was given the right to read)."""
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

def keyc(k,cmd):
    vk=ord(k.upper()); a=dict(key=k,code='Key'+k.upper(),windowsVirtualKeyCode=vk,modifiers=2)
    s.call('Input.dispatchKeyEvent',type='rawKeyDown',commands=[cmd],**a); s.call('Input.dispatchKeyEvent',type='keyUp',**a); time.sleep(.25)
def put(t):
    s.call('Browser.grantPermissions',origin=R,permissions=['clipboardReadWrite','clipboardSanitizedWrite']); go(R+'/r'); s.click(5,5)
    s.call('Runtime.evaluate',expression='navigator.clipboard.writeText('+json.dumps(t)+')',awaitPromise=True)
LOG="<script>var kept;for(const t of ['beforeinput','paste','copy','cut','input','keydown'])document.addEventListener(t,e=>{if(e.key=='Control')return;var d=e.clipboardData;if(t=='paste')kept=d;say(t+'@'+(e.target.id||e.target.nodeName)+(d?'['+[...d.types]+'|'+d.getData('text/plain').slice(0,20)+'|'+e.isTrusted+e.cancelable+e.bubbles+']':'')+(e.inputType||''))},true)</script>"
def show(name,html,act,read=False):
    PAGES['/p']=W+LOG+html; go(A+'/p'); act(); time.sleep(.3); said=s.eval("out.join(', ')"); at='\n     clipboard: '+str(held()) if read else ''; print(name+'\n     '+str(said)+at,flush=True)
F="<input id=f style='position:absolute;left:0;top:0;width:100px;height:30px' value=ab>"
put('from\nelsewhere')
V=lambda:keyc('v','paste')
show('paste into a field',F+"<script>setTimeout(()=>say('field '+f.value+' kept:'+(kept&&kept.getData('text/plain')+'|'+[...kept.types]+'|'+kept.items.length)),900)</script>",lambda:(s.click(90,15),V(),time.sleep(.8)))
show('preventDefault on paste',F+"<script>document.onpaste=e=>{e.preventDefault();setTimeout(()=>say('field '+f.value),50)}</script>",lambda:(s.click(90,15),V()))
show('no field has the focus','<p id=p>text</p>',lambda:(s.click(300,300),V()))
show('into contenteditable','<div id=h contenteditable style="position:absolute;left:0;top:0;width:200px;height:50px">x</div>',lambda:(s.click(100,20),V()))
show('into a read-only field',F.replace('value','readonly value'),lambda:(s.click(90,15),V()))
show('preventDefault on keydown stops it',F+"<script>onkeydown=e=>{if(e.key=='v')e.preventDefault()}</script>",lambda:(s.click(90,15),V()))
show('made up by script, in a click',F+B1.replace('top:0','top:60px')%"f.dispatchEvent(new ClipboardEvent('paste',{bubbles:true}));var d=new DataTransfer();d.setData('text/plain','mine');f.dispatchEvent(new ClipboardEvent('paste',{bubbles:true,clipboardData:d}));say('exec '+document.execCommand('paste')+' field '+f.value)",lambda:s.click(20,80))
C=lambda:keyc('c','copy'); X=lambda:keyc('x','cut')
show('copy with a selection','<p id=p>picked</p><script>getSelection().selectAllChildren(p)</script>',C,True)
put('before')
show('copy with nothing selected','<p id=p>text</p>',lambda:(s.click(300,300),C()),True)
show('copy: setData and preventDefault',"<p id=p>text</p><script>document.oncopy=e=>{e.clipboardData.setData('text/plain','set by the page');e.preventDefault()}</script>",lambda:(s.click(300,300),C()),True)
show('copy: setData and no preventDefault',"<p id=p>picked too</p><script>getSelection().selectAllChildren(p);document.oncopy=e=>{e.clipboardData.setData('text/plain','ignored')}</script>",C,True)
show('copy: preventDefault alone',"<p id=p>picked too</p><script>getSelection().selectAllChildren(p);document.oncopy=e=>e.preventDefault()</script>",C,True)
show('cut in a field',F+"<script>setTimeout(()=>say('field ['+f.value+']'),700)</script>",lambda:(s.click(90,15),s.eval('f.select()'),X(),time.sleep(.6)),True)
show('cut in plain text','<p id=p>plain words</p><script>getSelection().selectAllChildren(p)</script>',X,True)
put('pasted')
fr="style='position:absolute;left:0;top:100px;border:0;width:200px;height:100px'"
PAGES['/f']=W+LOG+F
show('frame of another origin with the focus: page and frame hear',f"<iframe src='{B}/f' {fr}></iframe>",lambda:(s.click(90,115),V()))
show('the focus in the page, a frame beside it',F+f"<iframe src='{B}/f' {fr}></iframe>",lambda:(s.click(90,15),V()))
PAGES['/f']=W+B1%"put('f','from the frame')"
show('allow set by script after it has loaded',f"<iframe id=i src='{B}/f' {fr}></iframe><script>setTimeout(()=>i.allow='clipboard-write',300)</script>",lambda:(time.sleep(.5),s.click(20,120)))
show('  and loaded again',f"<iframe id=i src='{B}/f' {fr}></iframe><script>setTimeout(()=>{{i.allow='clipboard-write';i.src=i.src}},300)</script>",lambda:(time.sleep(.9),s.click(20,120)))
show('allow taken away after it has loaded',f"<iframe id=i allow=clipboard-write src='{B}/f' {fr}></iframe><script>setTimeout(()=>i.removeAttribute('allow'),300)</script>",lambda:(time.sleep(.5),s.click(20,120)))
for al in ("clipboard-write 'none'","clipboard-write 'src'","clipboard-write *",f"clipboard-write {B}",f"clipboard-write {A}","camera; clipboard-write","clipboard-writes"):
    show('allow="'+al.replace(str(P),'P')+'"',f'<iframe allow="{al}" src="{B}/f" {fr}></iframe>',lambda:s.click(20,120))
s.close()
