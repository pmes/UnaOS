d='file://'+os.path.dirname(os.path.abspath(__file__))+'/files/'
U=[('file .js',d+'x.js'),('file module',d+'m.js'),('file .txt',d+'x.txt'),('file, none',d+'none.js'),('chrome:','chrome://resources/js/cr.js'),('about:','about:blank'),('data:','data:text/javascript,export default 1;window.ran=1'),('data: json','data:application/json,{"k":1}'),('ftp:','ftp://a.localhost/x.js'),('unknown:','nosuch:x')]
def body():
    out="""<p id=pp>x</p><div id=h></div><script>window.onerror=(m,u,l)=>{say('onerror '+m);return true};
function kind(n,u){return new Promise(r=>{
 var s=document.createElement('script');s.src=u;s.onload=()=>{say(n+' script: load');r()};s.onerror=()=>{say(n+' script: error');r()};h.append(s)})
 .then(()=>new Promise(r=>{var s=document.createElement('script');s.type='module';s.src=u;s.onload=()=>{say(n+' module: load');r()};s.onerror=()=>{say(n+' module: error');r()};h.append(s)}))
 .then(()=>import(u)).then(m=>say(n+' import(): '+Object.keys(m)),e=>say(n+' import(): '+e.name+': '+e.message))
 .then(()=>new Promise(r=>{try{var w=new Worker(u);w.onerror=e=>{say(n+' Worker: error '+e.message);r()};setTimeout(r,250)}catch(e){say(n+' Worker: '+e.name);r()}}))}
</script><script>(async()=>{"""
    for n,u in U: out+=f"await kind({n!r},{u!r});"
    out+=f"""await import('{d}x.json',{{with:{{type:'json'}}}}).then(m=>say('json '+JSON.stringify(m.default)),e=>say('json '+e.name+': '+e.message));
await import('{d}x.css',{{with:{{type:'css'}}}}).then(m=>say('css '+m.default),e=>say('css '+e.name+': '+e.message));
var im=new Image();await new Promise(r=>{{im.onload=im.onerror=e=>{{say('img '+e.type);r()}};im.src='{d}x.png'}});
var f=new FontFace('q','url({d}x.ttf)');await f.load().then(()=>say('font loaded'),e=>say('font '+e.name));
await fetch('{d}x.json').then(r=>r.text()).then(t=>say('fetch '+t),e=>say('fetch '+e.name));
var v=document.createElement('video');await new Promise(r=>{{v.onloadedmetadata=v.onerror=e=>{{say('video '+e.type);r()}};v.src='{d}x.mp4';setTimeout(r,500)}});
var l=document.createElement('link');l.rel='stylesheet';await new Promise(r=>{{l.onload=l.onerror=e=>{{say('link '+e.type);r()}};l.href='{d}x.css';h.append(l)}});say('css '+getComputedStyle(pp).color);say('done')}})()</script>"""
    return out
import shutil
subprocess=__import__('subprocess')
subprocess.run(['python3','-c',f"open('{d[7:]}x.png','wb').write(__import__('base64').b64decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=='))"])
shutil.copy(subprocess.run("fc-list : file | head -1 | tr -d ': '",shell=True,capture_output=True,text=True).stdout.strip(),d[7:]+'x.ttf')
def show(t): print('##',t); print('\n'.join('  '+l for l in s.eval("out.join('\\n')").replace(d,'FILES/').split('\n')))
P0='<script>var out=[];function say(x){out.push(String(x))}</script>'
PAGES['/p']=P0+body(); s.call('Page.navigate',url=A+'/p'); time.sleep(7); show('a page of http')
open(d[7:]+'page.html','w').write(P0+body()); s.call('Page.navigate',url=d+'page.html'); time.sleep(7); show('a page that is a file')
PAGES['/p']=P0+"<iframe sandbox='allow-scripts' srcdoc=\"<script src='"+d+"x.js' onload='top.postMessage(1,`*`)' onerror='top.postMessage(0,`*`)'></script>\"></iframe><script>onmessage=e=>say('srcdoc frame: '+(e.data?'load':'error'))</script>"; s.call('Page.navigate',url=A+'/p'); time.sleep(1); show('in a frame')
PAGES['/m.js']=f"import '{d}m.js'; window.st=1"; PAGES['/p']=P0+"<script type=module src=/m.js onerror=\"say('static import: error')\" onload=\"say('static import: load')\"></script>"; s.call('Page.navigate',url=A+'/p'); time.sleep(1); show("a module's own import")
