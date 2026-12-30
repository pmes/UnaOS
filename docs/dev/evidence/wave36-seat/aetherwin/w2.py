hear="<script>for(const t of ['click','auxclick'])addEventListener(t,e=>say(t+e.button+(e.ctrlKey?'c':'')+(e.shiftKey?'s':'')+' active='+navigator.userActivation.isActive))</script>"
print('# scripts')
def btn(js): return f"<button onclick=\"{js}\">x</button>"
o=f"var w=window.open('{A}/n');say(w===null?'null':'a window')"
case('open in a click',btn(o+";say(navigator.userActivation.isActive)"),click)
case('two opens in a click',btn(o+f";var v=window.open('{A}/n2');say(v===null?'null':'a window')"),click)
case('open and then a click on a _blank link by script',f"{btn(o+';l.click()')}<a id=l style='left:400px' href='{A}/n2' target=_blank>x</a>",click)
case('two _blank links clicked by script in a click',f"{btn('l.click();l2.click()')}<a id=l style='left:400px' href='{A}/n' target=_blank>x</a><a id=l2 style='left:400px' href='{A}/n2' target=_blank>x</a>",click)
case('open 1 s after a click',btn(f"setTimeout(()=>{{{o}}},1000)"),click,2)
case('open 5.5 s after a click',btn(f"setTimeout(()=>{{{o}}},5500)"),click,6.4)
case('open with no act',f"<button onclick=''>x</button><script>setTimeout(()=>{{{o}}},100)</script>",nothing)
case('a.click() with no act',f"<a id=l href='{A}/n' target=_blank>x</a><script>setTimeout(()=>l.click(),100)</script>",nothing)
case('form.submit() _blank with no act',f"<form id=f action='{A}/n' target=_blank></form><script>setTimeout(()=>f.submit(),100)</script>",nothing)
case('ctrl+click made by script with no act',f"<a id=l href='{A}/n'>x</a><script>setTimeout(()=>l.dispatchEvent(new MouseEvent('click',{{ctrlKey:true,bubbles:true,cancelable:true}})),100)</script>",nothing)
case('ctrl+click made by script in a click',f"<a id=l style='left:400px' href='{A}/n'>x</a>"+btn("l.dispatchEvent(new MouseEvent('click',{ctrlKey:true,bubbles:true,cancelable:true}))"),click)
case('middle auxclick made by script in a click',f"<a id=l style='left:400px' href='{A}/n'>x</a>"+btn("l.dispatchEvent(new MouseEvent('auxclick',{button:1,bubbles:true,cancelable:true}))"),click)
for f in ('noopener','noreferrer','width=300,height=200','popup'):
    case(f'open with {f}',btn(f"var w=window.open('{A}/n','_blank','{f}');say(w===null?'null':'a window')"),click)
case('open(about:blank), then its location',btn(f"var w=window.open('about:blank');setTimeout(()=>{{w.location='{B}/n'}},300)"),click,1.2)
case('open() in a mousedown',f"<button onmousedown=\"{o}\" onclick=\"{o}\">x</button>",click)
case('open() in a keydown of a letter',f"<script>onkeydown=()=>{{{o}}}</script>",lambda:s.key('a'))
case('open() in a keydown of Escape',f"<script>onkeydown=()=>{{{o}}}</script>",lambda:s.call('Input.dispatchKeyEvent',type='rawKeyDown',key='Escape',code='Escape',windowsVirtualKeyCode=27))
case('open(name) twice, by two clicks',btn(f"var w=window.open('{A}/n','kid');say(w===window.old);window.old=w"),lambda:(click(),time.sleep(.6),s.call('Target.activateTarget',targetId=me),time.sleep(.3),click()))
case('open(data:)',btn("var w=window.open('data:text/html,hi');say(w===null?'null':'a window')"),click)
case('open(blob:)',btn("var w=window.open(URL.createObjectURL(new Blob(['<title>b</title>'],{type:'text/html'})));say(w===null?'null':'a window')"),click)
case('open(file:)',btn("var w=window.open('file:///etc/hostname');say(w===null?'null':'a window')"),click)
case('in the opened page: opener, close',btn(f"window.w=window.open('{A}/n');setTimeout(()=>{{say(w.closed);say(w.document.title);w.close();setTimeout(()=>say(w.closed),200)}},400)"),click,1.2)
print('# frames')
PAGES['/f']=f"<style>*{{margin:0}}button,a{{position:absolute;left:0;top:0;width:200px;height:60px}}</style><button onclick=\"var w=window.open('{A}/n');top.postMessage(w===null?'null':'a window','*')\">x</button>"
PAGES['/fl']=f"<style>*{{margin:0}}button,a{{position:absolute;left:0;top:0;width:200px;height:60px}}</style><a href='{A}/n' target=_blank>x</a>"
PAGES['/fs']=f"<script>setTimeout(()=>{{var w=window.open('{A}/n');top.postMessage(w===null?'null':'a window','*')}},300)</script>"
for n,h in (('same origin',A),('another site',B)):
    case(f'frame, {n}: open in a click',f"<iframe src='{h}/f'></iframe>",click)
    case(f'frame, {n}: _blank link',f"<iframe src='{h}/fl'></iframe>",click)
    case(f'frame, {n}: open 300 ms after its load, the page pressed',f"<iframe style='top:200px' src='{h}/fs'></iframe>",click)
    case(f'frame, {n}: sandbox=allow-scripts, open in a click',f"<iframe sandbox='allow-scripts' src='{h}/f'></iframe>",click)
    case(f'frame, {n}: sandbox=allow-scripts allow-popups, open',f"<iframe sandbox='allow-scripts allow-popups' src='{h}/f'></iframe>",click)
    case(f'frame, {n}: sandbox=allow-popups, link',f"<iframe sandbox='allow-popups' src='{h}/fl'></iframe>",click)
    case(f'frame, {n}: sandbox allow-popups-to-escape-sandbox, link',f"<iframe sandbox='allow-popups allow-popups-to-escape-sandbox' src='{h}/fl'></iframe>",click)
    case(f'frame, {n}: no sandbox, middle click',f"<iframe src='{h}/fl'></iframe>",mouse('middle'))
    case(f'frame, {n}: sandbox="", middle click',f"<iframe sandbox src='{h}/fl'></iframe>",mouse('middle'))

case('the second open 1.2 s later in the same act',btn(o+f";setTimeout(()=>{{var v=window.open('{A}/n2');say(v===null?'null':'a window')}},1200)"),click,1.8)
case('two opens in a click with ctrl held',btn(o),mouse(mods=2))
case('open in a click, middle button, by auxclick',"<script>addEventListener('auxclick',()=>{"+o+"})</script><button>x</button>",mouse('middle'))
