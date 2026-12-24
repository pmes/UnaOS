"""Does a page keep the policies it came with when it changes its own address? Chromium, loopback."""
import sys,os,time,threading,http.server
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import cdp
LOG=[]; ONCE=[]
class H(http.server.BaseHTTPRequestHandler):
    def log_message(s,*a): pass
    def do_GET(s):
        LOG.append(s.path); s.send_response(200); s.send_header('Content-Type','text/html')
        if s.path.startswith('/page') and not (ONCE and 'once' in s.path): s.send_header('Content-Security-Policy',"connect-src 'none'; img-src 'none'")
        if s.path.startswith('/boxed'): s.send_header('Content-Security-Policy',"sandbox allow-scripts")
        s.end_headers(); s.wfile.write(b'<!doctype html><body>')
srv=http.server.ThreadingHTTPServer(('127.0.0.1',0),H); A=f'http://127.0.0.1:{srv.server_address[1]}'; threading.Thread(target=srv.serve_forever,daemon=True).start()
s=cdp.Session('<p>x')
for how in ["0","history.pushState(null,'','/moved')","history.replaceState(null,'','/moved?q')","location.hash='x'","history.pushState(null,'','/a');history.pushState(null,'','/b');history.back()"]:
    s.call('Page.navigate',url=A+'/page'); time.sleep(.5); s.eval(how+';1'); time.sleep(.3); LOG.clear()
    s.eval("fetch('/fetch').catch(()=>0);document.body.appendChild(new Image()).src='/img';1"); time.sleep(.5); where=s.eval('location.pathname+location.hash')
    s.call('Page.navigate',url=A+'/boxed'); time.sleep(.5); r=s.eval("(()=>{try{%s;return 'done'}catch(e){return e.name}})()"%how)
    print(how,'| at',where,'| asked:',[x for x in LOG if x in('/fetch','/img')],'| in a sandboxed page:',r,s.eval('self.origin'))
print('== what a document has from whom: asked (fetch, EventSource, WebSocket, picture) under connect-src and img-src none')
ASK="fetch(B+'/fetch').catch(()=>0);new EventSource(B+'/es');new WebSocket(B.replace('http','ws')+'/ws');document.documentElement.appendChild(document.createElement('img')).src=B+'/img';"
JS=lambda: ("var B='%s';"%A)+ASK
def show(name,js,path='/page'):
    s.call('Page.navigate',url=A+path); time.sleep(.5); LOG.clear(); s.eval(js+';1'); time.sleep(.9); print(name+':',sorted(x for x in LOG if x in('/fetch','/es','/ws','/img')) or 'nothing'); sys.stdout.flush()
S2='<scr'+'ipt>'
show('the page itself',JS()); show('a page without a policy',JS(),'/free')
show('document.open() and written anew',"document.open();document.write('<p>new'+'<scr'+'ipt>'+%r+'</scr'+'ipt>');document.close()"%JS())
show('a frame about:blank, written to',"var f=document.body.appendChild(document.createElement('iframe'));f.contentDocument.write('<scr'+'ipt>'+%r+'</scr'+'ipt>');f.contentDocument.close()"%JS())
show('a frame srcdoc',"var f=document.createElement('iframe');f.srcdoc='<scr'+'ipt>'+%r+'</scr'+'ipt>';document.body.appendChild(f)"%JS())
show('a frame srcdoc after pushState',"history.pushState(null,'','/moved');var f=document.createElement('iframe');f.srcdoc='<scr'+'ipt>'+%r+'</scr'+'ipt>';document.body.appendChild(f)"%JS())
show('a frame blob:',"var f=document.createElement('iframe');f.src=URL.createObjectURL(new Blob(['<scr'+'ipt>'+%r+'</scr'+'ipt>'],{type:'text/html'}));document.body.appendChild(f)"%JS())
show('a frame of a page without a policy, in one with',"var f=document.createElement('iframe');f.src='/free';f.onload=()=>f.contentWindow.eval(%r);document.body.appendChild(f)"%JS())
show('a frame of a page with a policy, in one without',"var f=document.createElement('iframe');f.src='/page';f.onload=()=>f.contentWindow.eval(%r);document.body.appendChild(f)"%JS(),'/free')
s.call('Page.navigate',url=A+'/page-once'); time.sleep(.5); ONCE.append(1); s.call('Page.reload'); time.sleep(.5); LOG.clear(); s.eval(JS()+'1'); time.sleep(.9); print('the same address loaded again, now without a policy:',sorted(x for x in LOG if x in('/fetch','/es','/ws','/img')) or 'nothing')
s.close()
