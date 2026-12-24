"""Focus, Tab and selection between a page and a frame (Chromium): what each window hears and which element is active."""
import html,sys,os,time
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from cdp import Session
LOG="<script>var L=[];addEventListener('focusin',e=>L.push('+'+(e.target.id||e.target.nodeName)));addEventListener('focusout',e=>L.push('-'+(e.target.id||e.target.nodeName)));for(const t of ['focus','blur'])addEventListener(t,e=>{if(e.target===window)L.push('w:'+t)});addEventListener('message',e=>{if(e.data&&e.data.run){var r;try{r=eval(e.data.run)}catch(x){r=x.name}e.source.postMessage({t:L.splice(0).join(' ')+' | '+(document.activeElement.id||document.activeElement.nodeName)+' '+document.hasFocus()+' sel='+getSelection()+' r='+r},'*')}})</script>"
INNER=LOG+"<body><button id=x1>1</button><p id=p>frame words here</p><input id=x2 value=field><a id=x3 href=#>l</a>"
def page(a,extra=''): return LOG+f"<body style='margin:0'><button id=a style='position:absolute;top:0'>a</button><p id=q style='position:absolute;top:20px;margin:0'>page words here</p><iframe id=f {a} style='position:absolute;left:0;top:60px;width:300px;height:200px;border:0' srcdoc=\"{html.escape(INNER)}\"></iframe><button id=b style='position:absolute;top:300px'>b</button><script>var got;addEventListener('message',e=>{{if(e.data.t)got=e.data.t}})</script>"
def st(s,n,run='0'):
    time.sleep(.15); t=s.eval("L.splice(0).join(' ')+' | '+(document.activeElement.id||document.activeElement.nodeName)+' '+document.hasFocus()+' sel='+getSelection()")
    s.eval(f"got='';f.contentWindow.postMessage({{run:{run!r}}},'*')"); time.sleep(.15); print(f"  {n} || T {t} || F {s.eval('got')}",flush=True)
def shift_tab(s):
    for t in ('keyDown','keyUp'): s.call('Input.dispatchKeyEvent',type=t,key='Tab',code='Tab',windowsVirtualKeyCode=9,modifiers=8)
for a in ['','sandbox=allow-scripts']:
    print('==',a or 'same origin'); s=Session(page(a)); st(s,'load')
    st(s,'script in the frame: x2.focus(), nobody has touched anything','x2.focus()'); st(s,'  after')
    s.click(5,8); st(s,'click a'); st(s,'script in the frame: x2.focus(), the person is in the page','x2.focus()'); st(s,'  after')
    s.click(5,8); st(s,'click a'); s.eval('f.focus()'); st(s,'the page: f.focus()'); s.eval('f.blur()'); st(s,'the page: f.blur()')
    s.click(5,8); s.eval('f.contentWindow.focus()'); st(s,'the page: f.contentWindow.focus()'); s.eval('a.focus()'); st(s,'the page: a.focus()')
    st(s,'script in the frame: window.focus()','window.focus()'); st(s,'  after'); st(s,'script in the frame: parent.focus()','parent.focus()'); st(s,'  after')
    s.eval('a.focus()'); st(s,'a.focus()')
    for i in range(6): s.key('Tab'); st(s,'Tab')
    for i in range(6): shift_tab(s); st(s,'Shift+Tab')
    def drag(x,y,u,v): s.m('mousePressed',x,y,button='left',clickCount=1); s.m('mouseMoved',(x+u)//2,(y+v)//2,button='left',buttons=1); s.m('mouseMoved',u,v,button='left',buttons=1); s.m('mouseReleased',u,v,button='left',clickCount=1)
    drag(2,28,90,28); st(s,'drag over the page\'s words')
    r=s.eval("0"); drag(10,60+48,110,60+48); st(s,'drag over the frame\'s words'); drag(2,28,60,60+48); st(s,'drag from the page into the frame'); drag(10,60+48,60,28); st(s,'drag from the frame out')
    s.call('Input.dispatchKeyEvent',type='keyDown',key='a',code='KeyA',windowsVirtualKeyCode=65,modifiers=2,commands=['selectAll']); st(s,'Ctrl+A with the frame')
    s.click(5,8); st(s,'click a'); s.close()
s=Session(LOG+"<body><button id=a>a</button><iframe id=f sandbox=allow-scripts srcdoc=\""+html.escape(LOG+"<input id=x autofocus>")+"\"></iframe><script>var got;addEventListener('message',e=>{if(e.data.t)got=e.data.t})</script>"); print('== autofocus in a frame of another origin'); st(s,'load'); s.close()
