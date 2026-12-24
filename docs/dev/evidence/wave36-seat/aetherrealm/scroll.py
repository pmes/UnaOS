"""Wheel and keys over and in a frame, as Chromium scrolls. Each line: what was done | the page's scrollY, the frame's, an inner box's | wheel and scroll events heard."""
import html,sys,os,time
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from cdp import Session
def page(frame_css='',attrs='',inner='',frame_body='<div style="height:900px">tall</div>'):
    doc=f"<!doctype html><style>body{{margin:0}}{frame_css}</style>{inner}{frame_body}<script>var L=[];addEventListener('wheel',e=>L.push('F:wheel'+(e.cancelable?'':'!')),{{passive:true}});addEventListener('scroll',e=>L.push('F:scroll'));addEventListener('message',e=>{{var b=document.getElementById('b');e.source.postMessage([scrollY,b?b.scrollTop:'-',L.splice(0).filter((x,i,a)=>x!==a[i-1]).join(' ')],'*')}})</script>"
    return f"<!doctype html><style>body{{margin:0}}iframe{{position:absolute;left:100px;top:50px;width:300px;height:200px;border:0}}</style><iframe id=i {attrs} srcdoc=\"{html.escape(doc)}\"></iframe><input id=t style='position:absolute;left:500px;top:60px'><div style='height:3000px'></div><script>var L=[],got;addEventListener('wheel',e=>L.push('T:wheel'),{{passive:true}});addEventListener('scroll',e=>L.push('T:scroll'));addEventListener('message',e=>{{got=e.data}})</script>"
def st(s,n):
    time.sleep(.45); s.eval("got=null;i.contentWindow.postMessage(1,'*')"); time.sleep(.1); g=s.eval("got") or ['?']*3
    print(f"  {n} | {s.eval('scrollY')},{g[0]},{g[1]} | {s.eval('L.splice(0).filter((x,i,a)=>x!==a[i-1]).join(` `)')} {g[2]}",flush=True)
for name,kw in [('sandboxed',dict(attrs='sandbox=allow-scripts')),('same origin',{}),("overscroll-behavior:contain on its html",dict(frame_css='html{overscroll-behavior:contain}')),('overflow:hidden on its html',dict(frame_css='html{overflow:hidden}')),('scrolling=no',dict(attrs='scrolling=no')),('a short document',dict(frame_body='<p>short</p>')),
    ('a scrolling box in it',dict(inner='<div id=b style="height:100px;overflow:auto"><div style="height:250px">in</div></div>'))]:
    print(name); s=Session(page(**kw)); st(s,'load')
    s.wheel(200,100,120); st(s,'wheel 120')
    s.wheel(200,100,5000); st(s,'wheel 5000')
    s.wheel(200,100,100); st(s,'wheel 100 more'); s.wheel(200,60,-60); st(s,'wheel -60')
    if name in('sandboxed','same origin','overflow:hidden on its html','a short document'):
        s.eval('scrollTo(0,0)'); st(s,'page to 0'); s.click(200,100); st(s,'click in it')
        for k in ['Home','ArrowDown','PageDown',' ','End','ArrowDown','PageDown','ArrowUp','Home','ArrowUp']: s.key(k); st(s,'key '+repr(k))
    s.close()
