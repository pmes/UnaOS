# A page sends the tab to data:, blob:, about:; error pages; what a page without a path of its own names by a relative address; canvas taint.
D="data:text/html,<title>D</title><script>window.ran=1</script>went"
def at(): return "location.href.slice(0,60)+' | origin='+self.origin+' ran='+window.ran+' title='+document.title.slice(0,40)"
def sent(n,html,act=nothing):
    PAGES['/p']='<style>a,button,iframe{position:absolute;left:0;top:0;width:200px;height:60px}</style>'+html
    s.call('Page.navigate',url=A+'/p'); time.sleep(.5); LOG.clear(); act(); time.sleep(.6)
    new=[t for t in tabs() if t['targetId']!=me]; print('##',n,'|',str(s.eval(at())).replace(str(P),'P'),'| new:',[t['url'][:50] for t in new])
    for t in new: s.call('Target.closeTarget',targetId=t['targetId'])
    s.call('Target.activateTarget',targetId=me); sys.stdout.flush()
J=__import__('json').dumps(D).replace('</','<\\/')
for n,h,a in (('location=',f'<script>setTimeout(()=>location={J},50)</script>',nothing),('location= after a click',f'<button onclick=\'location={J}\'>x</button>'.replace('<script>','&lt;script>').replace('<\\/','&lt;\\/').replace('<title>','&lt;title>').replace('</title>','&lt;/title>'),click),
 ('location.replace',f'<script>setTimeout(()=>location.replace({J}),50)</script>',nothing),('a link',f"<a href='{D}'>x</a>",click),('a link _blank',f"<a target=_blank href='{D}'>x</a>",click),
 ('window.open after a click',f'<button id=b>x</button><script>b.onclick=()=>window.open({J})</script>',click),('meta refresh',f'<meta http-equiv=refresh content="0;url=data:text/html,went">',nothing),
 ('a form',"<form action='data:text/html,went'><button>x</button></form>",click),('a frame sends the top',f'<iframe srcdoc="<script>onclick=()=>top.location=\'data:text/html,went\'</script>x"></iframe>',click),
 ('blob:',"<script>setTimeout(()=>location=URL.createObjectURL(new Blob(['<title>B</title><script>window.ran=1<\\/script>'],{type:'text/html'})),50)</script>",nothing),('about:blank',"<script>setTimeout(()=>location='about:blank',50)</script>",nothing),
 ('javascript: in a link',"<a href=\"javascript:window.ran=2;void 0\">x</a>",click),('a closed port',"<script>setTimeout(()=>location='http://a.localhost:1/<img src=x onerror=window.ran=1>?<script>window.ran=1<\\/script>',50)</script>",nothing)):
    sent(n,h,a)
s.call('Page.navigate',url='http://a.localhost:1/<b>?<script>window.ran=1</script>'); time.sleep(.6); print('## error page, typed |',s.eval(at()),'| storage',s.eval("try{localStorage.length}catch(e){e.name}"))
# relative media
import wave,io
w=io.BytesIO(); f=wave.open(w,'wb'); f.setnchannels(1); f.setsampwidth(2); f.setframerate(8000); f.writeframes(b'\0\0'*800); f.close(); open('/tmp/none','a').close() if 0 else None
fp=os.path.abspath('files/x.wav'); open(fp,'wb').write(w.getvalue())
T="""(async()=>{var out=[];for(const u of [%s]){for(const t of ['audio','img','link','font','track','poster']){await new Promise(r=>{var d=x=>{out.push(t+' '+u+' -> '+x);r()};setTimeout(()=>d('nothing'),400);
 if(t=='font'){new FontFace('q','url('+u+')').load().then(()=>d('loaded'),e=>d(e.name));return}
 if(t=='link'){var l=document.createElement('link');l.rel='stylesheet';l.onload=()=>d('load '+l.href);l.onerror=()=>d('error href='+JSON.stringify(l.href));l.href=u;document.documentElement.append(l);return}
 if(t=='track'||t=='poster'){r();return}
 var e=document.createElement(t);e.onload=()=>d('load');e.onloadedmetadata=()=>d('metadata');e.onerror=()=>d('error '+(e.error?e.error.code+' '+e.error.message:'')+' src='+JSON.stringify(e.src)+' current='+JSON.stringify(e.currentSrc));e.src=u})}}
 var a=document.createElement('a');a.href='/x';out.push('a href '+JSON.stringify(a.href)+' protocol '+a.protocol);return out.join('\\n  ')})()"""%','.join(repr(u) for u in (fp,'/'+fp,'a/b','file://'+fp,'mediasource:'+fp,'nosuch:'+fp,''))
def show(n,e):
    r=s.call('Runtime.evaluate',expression=e,awaitPromise=True,returnByValue=True); print('##',n); print('  '+str(r.get('result',{}).get('value',r)).replace(fp,'FILE').replace(str(P),'P')); sys.stdout.flush()
for n,u in (('a page of http',A+'/p'),('data: typed','data:text/html,x'),('about:blank','about:blank')):
    PAGES['/p']='x'; s.call('Page.navigate',url=u); time.sleep(.5); show(n,T)
PAGES['/p']="<iframe id=s srcdoc=x></iframe><iframe id=b></iframe><script>b.src=URL.createObjectURL(new Blob(['x'],{type:'text/html'}))</script>"; s.call('Page.navigate',url=A+'/p'); time.sleep(.6)
show('srcdoc',"frames[0].eval("+__import__('json').dumps(T)+")"); show('blob',"frames[1].eval("+__import__('json').dumps(T)+")")
# canvas taint
svg="<svg xmlns='http://www.w3.org/2000/svg' width='4' height='4'><rect width='4' height='4' fill='red'/></svg>"
C="""(async()=>{var out=[];for(const [n,u,c] of [['own picture','/w.png',null],['another site','%s/w.png',null],['another site, crossorigin, no leave','%s/w.png','anonymous'],['data:','data:image/svg+xml,'+encodeURIComponent("%s"),null]]){var i=new Image;if(c)i.crossOrigin=c;await new Promise(r=>{i.onload=r;i.onerror=r;i.src=u});var k=document.createElement('canvas').getContext('2d');try{k.drawImage(i,0,0);out.push(n+': '+k.getImageData(0,0,1,1).data)}catch(e){out.push(n+': '+e.name)}}return out.join('\\n  ')})()"""%(B,B,svg)
import base64
PAGES['/w.png']=type('X',(),{'encode':lambda s:base64.b64decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==')})()
PAGES['/p']='x'; s.call('Page.navigate',url=A+'/p'); time.sleep(.4); show('canvas',C)
