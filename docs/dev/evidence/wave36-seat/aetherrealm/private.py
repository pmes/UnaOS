"""A frame to loopback in a page that counts as public (Chromium's own override of the address space; everything here is on loopback)."""
import sys,os,time,threading,http.server,subprocess
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import cdp
HITS=[]
def serve(name):
    class H(http.server.BaseHTTPRequestHandler):
        def log_message(s,*a): pass
        def do_GET(s):
            if 'favicon' not in s.path: HITS.append(name+' '+s.path)
            b=(PAGE if s.path=='/page' else "<body>ok<script>top.postMessage('ran','*')</script>").encode()
            s.send_response(200); s.send_header('Content-Type','text/html'); s.send_header('Content-Length',str(len(b))); s.end_headers(); s.wfile.write(b)
    S=http.server.ThreadingHTTPServer(('127.0.0.1',0),H); threading.Thread(target=S.serve_forever,daemon=True).start(); return S.server_address[1]
P,Q=serve('page'),serve('private')
real=subprocess.Popen
for spaces in ['',f'127.0.0.1:{P}=public']:
    subprocess.Popen=lambda a,**k: real(a[:1]+([f'--ip-address-space-overrides={spaces}'] if spaces else [])+a[1:],**k)
    s=cdp.Session('<p>x'); subprocess.Popen=real
    for host in ['a.localhost','127.0.0.1']:
        PAGE=f"<script>var L=[];onmessage=e=>L.push(e.data)</script><iframe onload=\"L.push('load')\" src='http://b.localhost:{Q}/x'></iframe>"
        HITS.clear(); s.call('Page.navigate',url=f'http://{host}:{P}/page'); time.sleep(2)
        print(spaces.replace(str(P),'P') or 'as it is',host,'|',s.eval("L.join()+' '+isSecureContext+' '+(document.querySelector('iframe').contentDocument&&'readable')"),'|',HITS,flush=True)
    s.close()
print(real(['google-chrome','--version'],stdout=-1,text=True).communicate()[0].strip())
