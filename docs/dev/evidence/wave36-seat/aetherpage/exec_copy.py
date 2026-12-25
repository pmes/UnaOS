"""What execCommand('copy') does in Chromium, and when a press counts as the person's action. Real events, all on loopback.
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
print('== the command')
row('in a click',Q+b("hear();sel(q);say(cp())"))
row('no action',Q+"<script>onload=()=>{sel(q);say(cp())}</script>",lambda:0)
row('nothing selected',Q+b("hear();say(cp())"))
row('nothing selected, a listener sets and cancels',Q+"<script>document.addEventListener('copy',e=>{e.clipboardData.setData('text/plain','of the listener');e.preventDefault()})</script>"+b("say(cp())"))
row('selected, a listener sets and cancels',Q+"<script>document.addEventListener('copy',e=>{e.clipboardData.setData('text/plain','of the listener');e.preventDefault()})</script>"+b("sel(q);say(cp())"))
row('selected, a listener only sets',Q+"<script>document.addEventListener('copy',e=>{e.clipboardData.setData('text/plain','of the listener')})</script>"+b("sel(q);say(cp())"))
row('selected, a listener only cancels',Q+"<script>document.addEventListener('copy',e=>{e.preventDefault()})</script>"+b("sel(q);say(cp())"))
row('the command again inside the copy event',Q+"<script>document.addEventListener('copy',e=>{say('in '+cp())})</script>"+b("sel(q);say(cp())"))
row('twice in one click',Q+"<p id=r>other words</p>"+b("sel(q);say(cp());sel(r);say(cp())"))
for ms in (1000,4500,5500): row(f'{ms} ms after the click',Q+b(f"setTimeout(()=>{{sel(q);say(cp())}},{ms})"),CL,ms/1000+.4)
row('COPY in capitals, with arguments',Q+b("sel(q);say(document.execCommand('COPY',true,'mine'))"))
print('== fields')
TA="var t=document.createElement('textarea');t.value='of a field';document.body.appendChild(t);"
row('a textarea made, select()ed, removed',b(TA+"hear();t.select();say(cp());t.remove()"))
row('the same, focus() first and off the screen',b(TA+"t.style.cssText='position:fixed;left:-9999px';t.focus();t.select();say(cp());t.remove()"))
row('a readonly input',"<input id=i readonly value='read only'>"+b("i.select();say(cp())"))
row('a disabled input',"<input id=i disabled value='disabled'>"+b("i.select();say(cp())"))
row('an input hidden by display:none',"<input id=i style='display:none' value='hidden'>"+b("i.select();say(cp())"))
row('a password',"<input id=i type=password value='secret'>"+b("hear();i.select();say(cp())"))
row('a field with the focus and nothing selected, text picked',Q+"<input id=i value='abc'>"+b("hear();sel(q);i.focus();i.setSelectionRange(1,1);say(cp())"))
row('part of a field',"<input id=i value='abcdef'>"+b("i.focus();i.setSelectionRange(1,3);say(cp())"))
row('user-select:none text',"<p id=q style='user-select:none'>not to pick</p>"+b("sel(q);say(cp())"))
print('== what the page is told')
row('supported / enabled',Q+"<input id=i value=v>"+b("var f=c=>[document.queryCommandSupported(c),document.queryCommandEnabled(c)].join('/');say('copy '+f('copy')+' cut '+f('cut')+' paste '+f('paste'));sel(q);say('picked: copy '+f('copy')+' cut '+f('cut'));i.select();say('field: copy '+f('copy')+' cut '+f('cut'));i.type='password';i.select();say('password: copy '+f('copy'))"),read=False)
row('enabled with no action',Q+"<script>onload=()=>{var f=()=>document.queryCommandEnabled('copy');say(f());sel(q);say(f())}</script>",lambda:0,read=False)
row('cut in a field',"<input id=i value='abcdef'>"+b("hear();i.focus();i.setSelectionRange(1,3);say(document.execCommand('cut'));say(i.value)"))
row('cut of plain text',Q+b("hear();sel(q);say(document.execCommand('cut'));say(q.textContent)"))
print('== documents')
FR="<iframe id=i %s src='%s/f' style='position:absolute;left:0;top:0;border:0;width:300px;height:200px'></iframe>"
for name,attr,host in (("the page's origin",'',A),('another origin','',B),('another origin, allow=clipboard-write','allow=clipboard-write',B),("the page's origin, allow=clipboard-write 'none'","allow=\"clipboard-write 'none'\"",A)):
    PAGES['/f']=W+Q+b("sel(q);say(cp())"); row('a frame of '+name,FR%(attr,host))
PAGES['/f']=W+"<p id=q>of the frame</p>"
row("a page copies in its own origin's frame, click in the page",(FR%('',A)).replace('top:0;','top:200px;')+b("var w=i.contentWindow;w.getSelection().selectAllChildren(w.document.getElementById('q'));say(w.document.execCommand('copy'))"))
row('a document that is in no window',Q+b("var d=document.implementation.createHTMLDocument();say(d.execCommand('copy'))"))
print('== the press')
def press(): s.m('mousePressed',20,120,button='left',clickCount=1); time.sleep(.3); 
def rel(): s.m('mouseReleased',20,120,button='left',clickCount=1)
UA="say(event.type+' '+navigator.userActivation.isActive+' '+navigator.userActivation.hasBeenActive)"
row('what each event of a click finds',"<script>for(const t of ['pointerdown','mousedown','pointerup','mouseup','click','keydown','keypress','keyup'])addEventListener(t,event=>{%s},true)</script>"%UA+b(''),CL,read=False)
row('a key',"<script>for(const t of ['keydown','keypress','keyup'])addEventListener(t,event=>{%s},true)</script>"%UA,lambda:s.key('a'),read=False)
row('Escape',"<script>for(const t of ['keydown','keyup'])addEventListener(t,event=>{%s},true)</script>"%UA,lambda:s.key('Escape'),read=False)
row('writeText in mousedown, the button still down',b("put('pressed')",'onmousedown'),lambda:press()); rel()
row('execCommand in mousedown, the button still down',Q+b("sel(q);say(cp())",'onmousedown'),lambda:press()); rel()
row('writeText in pointerdown',b("put('pointer')",'onpointerdown'))
row('mousedown canceled, writeText in it',b("event.preventDefault();put('canceled')",'onmousedown'))
def drag(): s.m('mousePressed',20,120,button='left',clickCount=1); s.m('mouseMoved',300,300,button='left'); s.m('mouseReleased',300,300,button='left',clickCount=1)
row('pressed here, released elsewhere: writeText in mouseup',"<script>addEventListener('mouseup',()=>put('released'))</script>"+b(''),drag)
def right(): s.m('mousePressed',20,120,button='right',clickCount=1); s.m('mouseReleased',20,120,button='right',clickCount=1)
row('the right button',"<script>addEventListener('mousedown',()=>put('right'))</script>"+b(''),right)
row('the wheel',"<script>addEventListener('wheel',()=>put('wheel'))</script><p style='height:3000px'>",lambda:s.wheel(20,120,50))
def longpress(): press(); time.sleep(5.3); rel()
row('held 5.6 s: the click',b("put('late');%s"%UA.replace("'","'")),longpress)
row('held 5.6 s: the mouseup',b("put('late');%s"%UA,'onmouseup'),longpress)
PAGES['/f']=W+"<script>addEventListener('mousedown',()=>say('frame '+navigator.userActivation.isActive));setTimeout(()=>say('frame later '+navigator.userActivation.isActive+' '+navigator.userActivation.hasBeenActive),900)</script>"
for n,h in (("the page's origin",A),('another origin',B)):
    row('pressed in a frame of '+n+': page and frame',FR%('',h)+"<script>setTimeout(()=>say('page '+navigator.userActivation.isActive),900)</script>",lambda:press(),.9,read=False); rel()
PAGES['/f']=W+"<script>setTimeout(()=>say('frame '+navigator.userActivation.isActive),900)</script>"
for n,h in (("the page's origin",A),('another origin',B)):
    row('pressed in the page: a frame of '+n,(FR%('',h)).replace('top:0;','top:200px;')+b('')+"<script>setTimeout(()=>say('page '+navigator.userActivation.isActive),900)</script>",CL,.9,read=False)
s.close()
