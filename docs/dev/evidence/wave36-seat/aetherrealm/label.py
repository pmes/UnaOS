"""What the click a label passes on to its control carries (Chromium): by the mouse and by label.click()."""
import html,sys,os,time
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from cdp import Session
LOG="<script>var L=[];document.addEventListener('click',e=>L.push([e.target.id,e.constructor.name,e.isTrusted,e.clientX,e.clientY,e.screenX==e.clientX,e.offsetX,e.detail,e.button,e.pointerId,e.pointerType].join()),true)</script>"
C="<!doctype html><style>body{margin:0}*{position:absolute}</style>"+LOG+"<input type=checkbox id=c style='left:10px;top:40px;margin:0'><label for=c id=l style='left:40px;top:40px;width:60px;height:20px'>label</label><script>onmessage=e=>{if(e.data=='c')l.click();e.source.postMessage(L.splice(0).join(' '),'*')}</script>"
S=Session(C); S.click(50,50); time.sleep(.2); print('page, mouse:',S.eval("L.splice(0).join(' ')")); S.eval('l.click()'); print('page, click():',S.eval("L.splice(0).join(' ')")); S.close()
S=Session("<body style='margin:0'><iframe id=i style='position:absolute;left:100px;top:50px;border:0' srcdoc=\""+html.escape(C)+"\"></iframe><script>var got;onmessage=e=>got=e.data</script>"); time.sleep(.3)
S.click(150,100); time.sleep(.2); S.eval("i.contentWindow.postMessage(1,'*')"); time.sleep(.2); print('frame, mouse:',S.eval('got')); S.close()
