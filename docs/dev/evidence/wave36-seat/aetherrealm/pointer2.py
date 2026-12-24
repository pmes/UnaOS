"""frame-pointer-chromium.py without the wheel, for a frame of the page's origin and a sandboxed one: each document's own list."""
import html,sys,os,time
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from cdp import Session
LOG="<script>var L=[];(function(w){for(const t of ['mousedown','mouseup','click','dblclick','focusin','focusout','keydown','keyup','input','change','mouseover','mouseout','mousemove'])w.document.addEventListener(t,e=>L.push(t+'@'+(e.target.id||e.target.nodeName)+(('clientX' in e)?'('+e.clientX+','+e.clientY+')':'')),true);for(const t of ['focus','blur'])w.addEventListener(t,e=>{if(e.target===w)L.push('window '+t)})})(window)</script>"
TELL="<script>addEventListener('message',e=>{var f=document.getElementById('f'),c=document.getElementById('c');e.source.postMessage(L.splice(0).join(' ')+' | '+(document.activeElement.id||document.activeElement.nodeName)+' '+f.value+' '+c.checked+' '+document.hasFocus(),'*')})</script>"
CONTENT="<!doctype html><style>body{margin:0;font:14px sans-serif}input,textarea,button,select,label,a{position:absolute;left:10px}</style>"+LOG+"<input id=f style='top:10px' value=ab><input type=checkbox id=c style='top:40px'><label for=c style='top:40px;left:40px' id=l>label</label><a id=a href='#x' style='top:70px'>link</a><button id=b style='top:100px'>go</button><div style='height:180px'></div>"+TELL
def page(a): return "<!doctype html><style>body{margin:0}iframe{position:absolute;left:100px;top:50px;width:300px;height:200px;border:5px solid red;padding:7px}#t{position:absolute;top:0;left:0}</style>"+LOG+f"<input id=t><iframe id=i {a} srcdoc=\"{html.escape(CONTENT)}\"></iframe><script>var got;addEventListener('message',e=>got=e.data)</script>"
def st(n):
    time.sleep(.25); t=S.eval("L.splice(0).join(' ')+' | '+(document.activeElement.id||document.activeElement.nodeName)+' '+document.getElementById('t').value+' '+document.hasFocus()")
    S.eval("got='';document.getElementById('i').contentWindow.postMessage(1,'*')"); time.sleep(.15); print(n,'|| T',t,'|| F',S.eval('got'),flush=True)
for a in ['','sandbox=allow-scripts']:
    print('==',a or 'same origin'); S=Session(page(a)); st('load')
    S.move(105,55); st('move border'); S.move(130,80); st('move into field'); S.click(150,80); st('click field'); S.key('Z'); st('type'); S.click(128,112); st('click checkbox'); S.click(162,110); st('click label'); S.click(132,172); st('click button')
    S.click(20,10); st('click top field'); S.key('q'); st('type top'); S.click(200,200); st('click blank in frame'); S.key('k'); st('type with nothing focused'); S.move(600,400); st('move out'); S.click(600,400); st('click the page'); S.close()
