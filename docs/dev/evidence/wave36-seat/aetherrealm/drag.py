"""A press in a frame, released over the page around it, and the other way round (Chromium)."""
import html,sys,os,time
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from cdp import Session
I=html.escape("<body style='margin:0'>text<script>for(const t of ['mousedown','mousemove','mouseup','click'])addEventListener(t,e=>top.postMessage(t+'('+e.clientX+','+e.clientY+')','*'))</script>")
for a in ['','sandbox=allow-scripts']:
    S=Session("<body style='margin:0'><script>var got=[],own=[];onmessage=e=>got.push(e.data);for(const t of ['mousedown','mousemove','mouseup','click'])addEventListener(t,e=>own.push(t+'@'+e.target.nodeName))</script><iframe "+a+" style='position:absolute;left:100px;top:50px;border:0' srcdoc=\""+I+"\"></iframe>")
    for (x,y),(u,v) in [((120,60),(20,30)),((20,30),(120,60))]:
        S.move(x,y); S.eval("got=[];own=[]"); S.m('mousePressed',x,y,button='left',clickCount=1); S.m('mouseMoved',u,v,button='left',buttons=1); S.m('mouseReleased',u,v,button='left',clickCount=1); time.sleep(.3)
        print(a or 'same origin',(x,y),'to',(u,v),'| frame',S.eval("got.join()"),'| page',S.eval("own.join()"))
    S.close()
