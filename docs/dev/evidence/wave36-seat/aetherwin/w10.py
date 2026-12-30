# A top page whose own Content-Security-Policy says sandbox: what it is to itself, its frames and others.
import urllib.parse
def do_GET(h):
    u=urllib.parse.urlparse(h.path); q=dict(urllib.parse.parse_qsl(u.query))
    b=(PAGES['/p'] if u.path=='/p' else PAGES.get(u.path,'x')).encode()
    LOG.append(u.path+' cookie='+str(h.headers.get('Cookie'))+' origin='+str(h.headers.get('Origin'))+' site='+str(h.headers.get('Sec-Fetch-Site')))
    h.send_response(200); h.send_header('Content-Type','text/html'); h.send_header('Content-Length',str(len(b)))
    if 'csp' in q: h.send_header('Content-Security-Policy',q['csp'])
    h.end_headers(); h.wfile.write(b)
H.do_GET=do_GET
PAGES['/f']="<script>onmessage=e=>{};var o=[];try{o.push('storage '+localStorage.length)}catch(e){o.push('storage '+e.name)}try{o.push('parent '+parent.document.URL)}catch(e){o.push('parent '+e.name)}parent.postMessage(name+': origin '+self.origin+' '+o.join(' ')+' cookie='+(()=>{try{return document.cookie}catch(e){return e.name}})(),'*')</script>"
PAGES['/p']=r"""<iframe name=same src=/f></iframe><iframe name=blank></iframe><iframe name=srcdoc srcdoc="<script>parent.postMessage('srcdoc: origin '+self.origin,'*')</script>"></iframe><button id=b style="position:absolute;left:0;top:0;width:100px;height:50px">x</button><script>
var out=[];onmessage=e=>out.push('from '+e.origin+' '+e.data);
const T=(n,f)=>{try{Promise.resolve(f()).then(v=>out.push(n+' '+v),e=>out.push(n+' '+e.name))}catch(e){out.push(n+' '+e.name)}};
T('origin',()=>self.origin);T('location.origin',()=>location.origin);T('localStorage',()=>localStorage.length);T('sessionStorage',()=>sessionStorage.length);T('cookie',()=>'"'+document.cookie+'"');T('set cookie',()=>{document.cookie='a=1';return 'ok'});
T('indexedDB',()=>new Promise((r,j)=>{var q=indexedDB.open('x');q.onsuccess=()=>r('opened');q.onerror=()=>j(q.error)}));T('caches',()=>caches.keys().then(()=>'there'));T('locks',()=>navigator.locks.request('x',()=>'held'));T('sw',()=>navigator.serviceWorker.getRegistrations().then(()=>'there'));
T('blob',()=>URL.createObjectURL(new Blob(['x'])).split('/')[0]);T('fetch',()=>fetch('/f').then(r=>r.status));T('worker',()=>{new Worker('/w.js');return 'made'});T('domain',()=>{document.domain=document.domain;return 'set'});
T('history',()=>{history.pushState(1,'','/other');return location.pathname});T('alert',()=>{alert(1);return 'returned'});T('broadcast',()=>{new BroadcastChannel('x').postMessage(1);return 'ok'});T('secure',()=>isSecureContext);
setTimeout(()=>{T('own frame',()=>frames.same.document.URL);T('blank frame',()=>frames.blank.document.URL);T('blank origin',()=>frames.blank.origin)},400);
b.onclick=()=>{T('open',()=>String(window.open('/f')))};
</script><form id=f action=/sent><button id=s style="position:absolute;left:0;top:60px;width:100px;height:50px">s</button></form>"""
for csp in ('sandbox','sandbox allow-scripts','sandbox allow-scripts allow-popups allow-forms','sandbox allow-scripts allow-same-origin',''):
    LOG.clear(); s.call('Page.navigate',url=A+'/p?'+urllib.parse.urlencode({'csp':csp})); time.sleep(1.2)
    s.m('mousePressed',20,20,button='left',clickCount=1); s.m('mouseReleased',20,20,button='left',clickCount=1); time.sleep(.4)
    r=str(s.eval("typeof out=='undefined'?'no script':out.join('\\n')+'\\nreferrer policy href '+location.pathname")); new=[t['url'] for t in tabs() if t['targetId']!=me]
    for t in tabs():
        if t['targetId']!=me: s.call('Target.closeTarget',targetId=t['targetId'])
    s.call('Target.activateTarget',targetId=me); s.m('mousePressed',20,80,button='left',clickCount=1); s.m('mouseReleased',20,80,button='left',clickCount=1); time.sleep(.5)
    print('##',csp or 'none'); print('  '+r.replace(str(P),'P').replace('\n','\n  ')); print('  new tabs',[n.replace(str(P),'P') for n in new],'| after the form',str(s.eval('location.pathname'))); [print('   asked',l.replace(str(P),'P')) for l in LOG]
