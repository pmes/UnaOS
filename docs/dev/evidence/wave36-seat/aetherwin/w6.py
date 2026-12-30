SC={'/syntax.js':"secret word here",'/throw.js':"throw new Error('SECRET')",'/str.js':"throw 'SECRET'",'/later.js':"setTimeout(()=>{throw new Error('SECRET')},0)",'/reject.js':"Promise.reject(new Error('SECRET'))",'/fn.js':"function theirs(){throw new Error('SECRET')};function call(f){f()}",'/listen.js':"addEventListener('zap',()=>{throw new Error('SECRET')})",'/report.js':"reportError(new Error('SECRET'))",'/calls.js':"mine()",'/json.js':'{"secret":"SECRET"}','/evals.js':"eval('throw new Error(\"SECRET\")')",'/ok.js':"var fine=1"}
old=H.do
def do(s,body=b''):
    u=urllib.parse.urlparse(s.path); cors='cors' in u.query
    if u.path=='/go': s.send_response(302); s.send_header('Location',urllib.parse.unquote(u.query)); s.send_header('Access-Control-Allow-Origin','*'); s.send_header('Content-Length','0'); s.end_headers(); return
    if u.path in SC:
        b=SC[u.path].encode(); s.send_response(200); s.send_header('Content-Type','text/javascript'); 
        if cors: s.send_header('Access-Control-Allow-Origin','*')
        s.send_header('Content-Length',str(len(b))); s.end_headers(); s.wfile.write(b); return
    old(s,body)
H.do=do
P0="""<script>var out=[];function say(x){out.push(String(x).replace(/https?:..[^/ ]*/g,'H'))}
function mine(){throw new Error('of the page')}
onerror=function(m,u,l,c,e){say('onerror ['+m+'] ['+u+'] '+l+':'+c+' '+(e===null?'null':typeof e=='object'?e.name+':'+e.message:typeof e+':'+e));return true};
addEventListener('error',e=>{if(e.target===window)say('event ['+e.message+'] ['+e.filename+'] '+e.lineno+':'+e.colno+' '+(e.error===null?'null':'an error'))});
addEventListener('unhandledrejection',e=>{say('unhandledrejection '+e.reason)});</script>"""
def run(t,html,w=.5):
    PAGES['/p']=P0+html; s.call('Page.navigate',url=A+'/p'); time.sleep(w); print('##',t); print('   '+str(s.eval("out.join('\\n   ')")).replace(str(P),'P'))
for f in SC:
    for n,src,at in (('own',A+f,''),('other site',B+f,''),('other site, crossorigin',B+f+'?cors','crossorigin')):
        more={'/fn.js':"<script>try{theirs()}catch(e){say('caught '+e.message+' stack has file: '+/fn.js/.test(e.stack))}theirs()</script><script>call(()=>{throw new Error('of the page')})</script>",'/listen.js':"<script>dispatchEvent(new Event('zap'))</script>"}.get(f,'')
        run(f'{f} {n}',f"<script src='{src}' {at}></script>{more}")
run('own address sent on to the other site',f"<script src='{A}/go?{B}/throw.js'></script>")
run('own address sent on, syntax',f"<script src='{A}/go?{B}/syntax.js'></script>")
run('other address sent on to the page\'s own',f"<script src='{B}/go?{A}/throw.js'></script>")
run('handler attribute set by the other site\'s script, inline script of a data: address',"<script src='data:text/javascript,throw new Error(1)'></script>")
for f in ('/syntax.js','/throw.js','/later.js','/str.js'):
    for n,h in (('own',A),('other',B)):
        run(f'importScripts {f} {n}',"<script>var w=new Worker(URL.createObjectURL(new Blob([`onerror=(m,u,l,c,e)=>{postMessage('in worker onerror ['+m+'] '+u+' '+l+':'+c+' '+(e===null?'null':e&&e.name+':'+e.message))};try{importScripts('"+h+f+"');postMessage('done')}catch(e){postMessage('caught '+(e.name||typeof e)+': '+(e.message||e))}`])));w.onmessage=e=>say(e.data);w.onerror=e=>{say('worker.onerror ['+e.message+'] ['+e.filename+'] '+e.lineno);e.preventDefault()}</script>",.8)
