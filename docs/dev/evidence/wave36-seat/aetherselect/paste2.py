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
put('secret')
V=lambda:keyc('v','paste')
G="(k&&k.getData('text/plain'))+'/'+(k&&[...k.types])+'/'+(k&&k.items.length)"
show('when a kept clipboardData is empty',F+"<script>var k,it;function r(n){say(n+' '+"+G+")}document.addEventListener('paste',e=>{k=e.clipboardData;it=k.items[0];it.getAsString(t=>say('getAsString asked in the event: '+t));r('in the listener');Promise.resolve().then(()=>r('microtask'));queueMicrotask(()=>r('microtask 2'));setTimeout(()=>{r('timer');say('item '+(it.kind+it.type));it.getAsString(t=>say('asked later: '+t))},0)});document.addEventListener('paste',()=>r('the next listener'));window.addEventListener('paste',()=>r('window, bubbling'));f.addEventListener('beforeinput',e=>{r('beforeinput');say('its data '+e.data+' '+(e.dataTransfer&&e.dataTransfer.getData('text/plain')))})</script>",lambda:(s.click(90,15),V(),time.sleep(.5)))
show('a frame of the page beside it, listening',F+"<iframe id=i srcdoc=\"<script>for(const t of ['paste','copy'])addEventListener(t,()=>parent.say('FRAME HEARD '+t),true)</script>\"></iframe><script>document.addEventListener('paste',e=>say('frame.event '+(i.contentWindow.event&&i.contentWindow.event.type)+' window.event '+(window.event&&window.event.type)))</script>",lambda:(s.click(90,15),V()))
C=lambda:keyc('c','copy')
show('copy kept',"<p id=p>words</p><script>var k;getSelection().selectAllChildren(p);document.addEventListener('copy',e=>{k=e.clipboardData;k.setData('text/plain','mine');say('in '+k.getData('text/plain'));setTimeout(()=>say('later ['+k.getData('text/plain')+'] '+[...k.types]),0)})</script>",C,True)
show('copy in a field with a part selected',F.replace('value=ab','value=abcdef')+"<script>f.focus();f.setSelectionRange(1,4)</script>",C,True)
put('kept')
show('copy in a password field',F.replace('<input','<input type=password').replace('value=ab','value=abcdef')+"<script>f.focus();f.setSelectionRange(1,4)</script>",C,True)
show('copy in a field with nothing selected, words of the page selected',F+"<p id=p style='margin-top:80px'>words</p><script>getSelection().selectAllChildren(p);f.focus();f.setSelectionRange(1,1)</script>",C,True)
show('copy in a textarea',"<textarea id=f></textarea><script>f.value='one\\ntwo\\nthree';f.focus();f.setSelectionRange(2,9)</script>",C,True)
put('kept')
show('copy in a read-only field',F.replace('value=ab','readonly value=abcdef')+"<script>f.focus();f.setSelectionRange(0,3)</script>",C,True)
show('copy in a number field',F.replace('<input','<input type=number').replace('value=ab','value=1234')+"<script>f.focus();f.select()</script>",C,True)
s.close()
