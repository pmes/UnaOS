import sys,os,time,threading,http.server
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from cdp import Session
def site(P):
    class H(http.server.BaseHTTPRequestHandler):
        def do_GET(s):
            b=P.get(s.path,'').encode(); s.send_response(200); s.send_header('Content-Type','text/html'); s.send_header('Content-Length',str(len(b))); s.end_headers(); s.wfile.write(b)
        def log_message(s,*a): pass
    v=http.server.ThreadingHTTPServer(('127.0.0.1',0),H); threading.Thread(target=v.serve_forever,daemon=True).start(); return 'http://127.0.0.1:%d'%v.server_port
hear="<!doctype html><script>var hit=[]; onmessage=e=>hit.push(e.data)</script>"
A={}; B={}; T={}; a=site(A); b=site(B); t=site(T)
A['/']="<script>parent.postMessage('a first','*')</script>"; A['/two']="<script>parent.postMessage('a second','*')</script>"
A['/blank']="<script>if(!name){name='x';location='about:blank'}</script>"
B['/beside']=f"<script>try{{parent.frames[0].location.replace('{a}/two')}}catch(x){{top.postMessage(x.name,'*')}}</script>"
A['/beside']=f"<script>try{{parent.frames[0].location.replace('{a}/two')}}catch(x){{top.postMessage(x.name,'*')}}</script>"
A['/kid']="<script>try{parent.location='/x'}catch(x){top.postMessage(x.name,'*')}</script>"; B['/mid']=f"<iframe src='{a}/kid'></iframe>"
T['/1']=hear+f"<iframe src='{a}/'></iframe><script>onload=()=>{{var f=document.createElement('iframe');f.src='{b}/beside';document.body.append(f)}}</script>"
T['/2']=hear+f"<iframe src='{a}/'></iframe><script>onload=()=>{{var f=document.createElement('iframe');f.src='{a}/beside';document.body.append(f)}}</script>"
T['/3']=hear+f"<iframe src='{a}/'></iframe><script>onload=()=>{{var f=document.createElement('iframe');f.sandbox='allow-scripts allow-same-origin';f.src='{a}/beside';document.body.append(f)}}</script>"
T['/4']=hear+f"<iframe id=i src='{a}/blank'></iframe>"; T['/5']=hear+f"<iframe src='{b}/mid'></iframe>"
def go(p):
    s=Session("x"); s.eval(f"location='{t}{p}'"); time.sleep(1.2); return s
for p,n in [('/1','a frame beside it, other origin'),('/2','same origin'),('/3','same origin, sandboxed'),('/5','the frame around it, other origin')]:
    s=go(p); print(n,'|',s.eval("hit.join()")); s.close()
s=go('/4'); print('about:blank by the frame |',s.eval("String(i.contentDocument)")); s.eval("i.contentWindow.location='about:blank'"); time.sleep(.6); print('by the page |',s.eval("(i.contentDocument?i.contentDocument.URL+' '+i.contentWindow.origin:'null')")); s.close()
