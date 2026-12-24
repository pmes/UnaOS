"""Focus and Tab among several frames (Chromium): every document says who it is, what it heard, its active element."""
import html,sys,os,time
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from cdp import Session
def log(n): return "<script>var N='"+n+"',L=[];addEventListener('focusin',e=>L.push('+'+(e.target.id||e.target.nodeName)));addEventListener('focusout',e=>L.push('-'+(e.target.id||e.target.nodeName)));for(const t of ['focus','blur'])addEventListener(t,e=>{if(e.target===window)L.push('w:'+t)});addEventListener('keydown',e=>L.push('key '+e.key));function say(){return N+': '+L.splice(0).join(' ')+' | '+(document.activeElement.id||document.activeElement.nodeName)+' '+document.hasFocus()}addEventListener('message',e=>{var d=e.data;if(d.run&&(d.to==N)){try{eval(d.run)}catch(x){L.push(x.name)}}if(d.ask||d.run){if(d.ask)top.postMessage({t:say()},'*');for(var i=0;i<frames.length;i++)frames[i].postMessage(d,'*')}})</script>"
def fr(id,doc,a='',x=''): return f"<iframe id={id} {a} {x} style='display:block;border:0;width:300px;height:90px;margin:0' srcdoc=\"{html.escape(doc)}\"></iframe>"
def two(n): return log(n)+f"<body style='margin:0'><input id={n}1 style='height:20px'><input id={n}2 style='height:20px'>"
def st(s,n):
    time.sleep(.2); s.eval("got=[];for(var i=0;i<frames.length;i++)frames[i].postMessage({ask:1},'*')"); time.sleep(.2); print('  '+n+' || '+s.eval("say()+' || '+got.sort().join(' || ')"),flush=True)
def run(s,to,js): s.eval(f"for(var i=0;i<frames.length;i++)frames[i].postMessage({{to:{to!r},run:{js!r}}},'*')"); time.sleep(.2)
def tab(s,back=False):
    for t in ('keyDown','keyUp'): s.call('Input.dispatchKeyEvent',type=t,key='Tab',code='Tab',windowsVirtualKeyCode=9,modifiers=8 if back else 0)
def top(body): return log('T')+"<script>var got=[];addEventListener('message',e=>{if(e.data.t)got.push(e.data.t)})</script><body style='margin:0'><input id=a style='display:block;height:20px'>"+body+"<input id=b style='display:block;height:20px'>"
SB='sandbox=allow-scripts'
for ka in ['',SB]:
    print('== two frames side by side,',ka or 'same origin'); s=Session(top(fr('f',two('F'),ka)+fr('g',two('G'),ka))); s.click(5,30); st(s,'click F1')
    run(s,'F',"document.getElementById('F2').focus()"); st(s,'F, which has the focus: F2.focus()')
    run(s,'G',"document.getElementById('G2').focus()"); st(s,'G, which has not: G2.focus()')
    run(s,'F',"parent.frames[1].focus()"); st(s,'F: parent.frames[1].focus()')
    s.click(5,30); run(s,'F',"parent.focus()"); st(s,'click F1; F: parent.focus()')
    s.click(5,30); s.eval("a.focus()"); st(s,'click F1; the page: a.focus()'); s.key('q'); st(s,'key q')
    s.eval("a.focus();dispatchEvent(new KeyboardEvent('keydown',{key:'Tab',bubbles:true}));a.dispatchEvent(new KeyboardEvent('keydown',{key:'Tab',keyCode:9,bubbles:true}))"); st(s,'the page: a made-up Tab')
    s.close()
for a,b in [('',''),('',SB),(SB,''),(SB,SB)]:
    print('== a frame in a frame:',a or 'same origin','/',b or 'same origin'); m=log('M')+"<body style='margin:0'><input id=M1 style='display:block;height:20px'>"+fr('n',two('N'),b).replace('height:90px','height:40px')+"<input id=M2 style='display:block;height:20px'>"
    s=Session(top(fr('m',m,a))); s.click(5,8); st(s,'click a')
    for i in range(6): tab(s); st(s,'Tab')
    for i in range(6): tab(s,True); st(s,'Shift+Tab')
    s.click(5,30); run(s,'M',"n.focus()" if True else ''); st(s,'click M1; M: n.focus()'); run(s,'M',"M1.focus()"); st(s,'M: M1.focus()'); run(s,'N',"N1.focus()"); st(s,'N: N1.focus()'); s.close()
for name,doc in [('no stops',log('F')+'<p>words'),('no stops, sandboxed',log('F')+'<p>words'),('only tabindex=-1',log('F')+'<p tabindex=-1 id=t>words'),('tabindex=2 in it',log('F')+'<p id=z tabindex=0>0</p><p id=t tabindex=2>2')]:
    print('== a frame with',name); s=Session(top(fr('f',doc,SB if 'sandboxed' in name else ''))); s.click(5,8); st(s,'click a')
    for i in range(3): tab(s); st(s,'Tab')
    for i in range(3): tab(s,True); st(s,'Shift+Tab')
    s.close()
