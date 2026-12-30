# A page's CSP sandbox and a frame's own sandbox attribute together.
import urllib.parse
def do_GET(h):
    u=urllib.parse.urlparse(h.path); q=dict(urllib.parse.parse_qsl(u.query)); b=PAGES.get(u.path,'x').encode(); LOG.append(u.path)
    h.send_response(200); h.send_header('Content-Type','text/html'); h.send_header('Content-Length',str(len(b)))
    if 'csp' in q: h.send_header('Content-Security-Policy',q['csp'])
    h.end_headers(); h.wfile.write(b)
H.do_GET=do_GET
PAGES['/f']="<form id=f action=/sent><button id=s>s</button></form><iframe name=in></iframe><script>var o='origin '+self.origin+' storage ';try{o+=localStorage.length}catch(e){o+=e.name}try{o+=' inner '+frames[0].origin}catch(e){o+=' inner '+e.name}setTimeout(()=>{s.click();setTimeout(()=>parent.postMessage(o+' popup '+!!window.open('about:blank'),'*'),50)},50)</script>"
PAGES['/sent']="<script>parent.postMessage('form sent','*')</script>"
for csp in ('sandbox allow-scripts','sandbox allow-scripts allow-forms','sandbox allow-scripts allow-same-origin allow-forms',''):
  for own in ('none','','allow-scripts','allow-scripts allow-same-origin','allow-scripts allow-forms allow-same-origin'):
    PAGES['/p']="<script>var out=[];onmessage=e=>out.push(e.data)</script><iframe src=/f %s></iframe>"%('' if own=='none' else "sandbox='%s'"%own)
    s.call('Page.navigate',url=A+'/p?'+urllib.parse.urlencode({'csp':csp} if csp else {})); time.sleep(.5)
    print('%s | %s | %s'%(csp or 'no policy',own if own=='none' else 'own "%s"'%own,str(s.eval("out.sort().join(' ; ')||'silent'")).replace(str(P),'P'))); sys.stdout.flush()
