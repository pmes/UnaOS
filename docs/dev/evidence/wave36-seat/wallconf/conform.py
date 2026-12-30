"""Measures the rows in rows/*.txt in Chromium, on loopback alone:  sealed.sh python3 conform.py rows/a.txt ... > (writes rows/a.chromium.txt)
A row file: '#@ /path | Header: value' begins a page (the first one is the top page; the header Status is the answer's number), '#! verb args' is a step done once the pages are quiet:
click x y, move x y, key k, eval js, await js (until it is true); '#* NAME: a ;; b' runs all of it once for each value of {NAME}.  In a page {LIB} is lib.js, {A} {B} {C} are origins of three sites, {S} another port of {A}'s,
{D1} {D2} two hosts of one site (a file with -domain in its name is shown from {D1}), {ROWS} the directory of these files, {attr:/p} page /p as an attribute's text, {data:/p} the same as a data: address.
handlers/aether/tests/conform_rows.rs reads the same files the same way and compares."""
import sys,os,re,time,threading,http.server,html,urllib.parse
HERE=os.path.dirname(os.path.abspath(__file__)); sys.path.insert(0,os.path.join(HERE,'..','aetherrealm')); sys.path.insert(0,os.environ.get('CDP',HERE))
import cdp
LIB='<script>'+open(HERE+'/rows/lib.js').read()+'</script>'
PAGES={}; HOSTS={}
def parse(t):
    pages={}; steps=[]; top=cur=None
    for l in t.split('\n'):
        if l.startswith('#@ '):
            p=l[3:].split(' | '); cur=p[0].strip(); pages[cur]=[p[1:],'']; top=top or cur
        elif l.startswith('#! '): steps.append(l[3:])
        elif l.startswith('##') or l.startswith('#* '): pass
        elif cur: pages[cur][1]+=l+'\n'
    return pages,steps,top
def expand(pages,s):
    s=s.replace('{LIB}',LIB).replace('{ROWS}',HERE+'/rows')
    def f(m):
        b=expand(pages,pages[m[2]][1])
        return b.replace('&','&amp;').replace('"','&quot;') if m[1]=='attr' else 'data:text/html,'+urllib.parse.quote(b,safe='')
    s=re.sub(r'\{(attr|data):(/[^}]*)\}',f,s)
    for k,v in HOSTS.items(): s=s.replace('{'+k+'}',v)
    return s
class H(http.server.BaseHTTPRequestHandler):
    def log_message(s,*a): pass
    def do_GET(s):
        p=PAGES.get(s.path.split('?')[0]); hs=[h.split(': ',1) for h in (p[0] if p else ['Status: 404'])]; s.send_response(int(dict(hs).get('Status',200)))
        for k,v in hs: s.send_header(k,expand(PAGES,v)) if k!='Status' else None
        b=(expand(PAGES,p[1]) if p else '').encode(); s.send_header('Content-Type',{'js':'text/javascript','svg':'image/svg+xml'}.get(s.path.split('.')[-1],'text/html')); s.send_header('Content-Length',str(len(b))); s.end_headers(); s.wfile.write(b)
def servers():
    v=[http.server.ThreadingHTTPServer(('127.0.0.1',0),H)]; P=v[0].server_port
    v+=[http.server.ThreadingHTTPServer((h,P),H) for h in ('127.0.0.2','127.0.0.3')]; v.append(http.server.ThreadingHTTPServer(('127.0.0.1',0),H))
    for x in v: threading.Thread(target=x.serve_forever,daemon=True).start()
    HOSTS.update(A=f'http://127.0.0.1:{P}',B=f'http://127.0.0.2:{P}',C=f'http://127.0.0.3:{P}',S=f'http://127.0.0.1:{v[3].server_port}',D1=f'http://one.site.localhost:{P}',D2=f'http://two.site.localhost:{P}')
def quiet(s):
    was=None; still=0
    for _ in range(60):
        time.sleep(.2); now=s.eval("typeof out=='object'?out.length:-1"); still=still+1 if now==was else 0; was=now
        if still>=4: return
def variants(t):
    v=[('',t)]
    for m in re.finditer(r'^#\* (\w+): (.*)$',t,re.M): v=[(n+x.strip()+' | ',u.replace('{'+m[1]+'}',x.strip())) for n,u in v for x in m[2].split(' ;; ')]
    return v
def one(s,t,host):
    global PAGES
    pages,steps,top=parse(t); PAGES=pages
    s.call('Page.navigate',url=HOSTS[host]+top); quiet(s)
    for st in steps:
        v,_,a=st.partition(' ')
        if v=='click': x,y=map(float,a.split()); s.move(x,y); s.click(x,y)
        elif v=='move': x,y=map(float,a.split()); s.move(x,y)
        elif v=='key': s.key(a)
        elif v=='await':
            for _ in range(200):
                if s.eval('!!('+expand(pages,a)+')') is True: break
                time.sleep(.1)
            else: raise SystemExit('waited for '+a)
        elif v=='eval': s.eval(expand(pages,a)+';0')
        quiet(s)
    r=s.eval("typeof out=='object'?out.join('\\n'):'TOP GONE '+location.pathname")
    if not isinstance(r,str): r='NO ANSWER '+repr(r)
    for k in ('A','B','C','S','D1','D2'): r=r.replace(HOSTS[k],'{'+k+'}')
    return r.split('\n')
def run(path):
    out=[]
    for name,t in variants(open(path).read()):
        s=cdp.Session('<p>x'); out+=[name+l for l in one(s,t,'D1' if '-domain' in path else 'A')]; s.close()
    r='\n'.join(sorted(out))
    open(path[:-4]+'.chromium.txt','w').write(r+'\n'); print('==',os.path.basename(path)); print(r)
if __name__=='__main__':
    servers()
    for p in sys.argv[1:]: run(p)
