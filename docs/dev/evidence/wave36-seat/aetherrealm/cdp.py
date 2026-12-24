"""Real clicks and keys in headless Chrome over its debugging port (loopback). Session(page_html).click(x,y) .key('a') .wheel(x,y,dy) .move(x,y) .eval(js)"""
import subprocess,socket,json,os,base64,struct,time,tempfile,re,urllib.request
class Session:
    def __init__(s,html,name='p'):
        d=os.path.dirname(os.path.abspath(__file__)); s.dir=tempfile.mkdtemp(dir=d); f=f'{s.dir}/{name}.html'; open(f,'w').write(html)
        s.p=subprocess.Popen(['google-chrome','--headless','--no-sandbox','--disable-gpu','--hide-scrollbars','--window-size=800,600','--remote-debugging-port=0','--remote-allow-origins=*','--user-data-dir='+s.dir+'/u','file://'+f],stderr=subprocess.PIPE,stdout=subprocess.DEVNULL,text=True)
        while True:
            l=s.p.stderr.readline(); m=re.search(r'ws://([^:/]+):(\d+)/',l)
            if m: break
        port=int(m[2]); op=urllib.request.build_opener(urllib.request.ProxyHandler({}))
        for _ in range(50):
            t=[x for x in json.load(op.open(f'http://127.0.0.1:{port}/json')) if x['type']=='page']
            if t: break
            time.sleep(.1)
        path=t[0]['webSocketDebuggerUrl'].split(str(port),1)[1]
        s.k=socket.create_connection(('127.0.0.1',port)); s.k.sendall(f'GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {base64.b64encode(os.urandom(16)).decode()}\r\nSec-WebSocket-Version: 13\r\n\r\n'.encode())
        s.b=b''
        while b'\r\n\r\n' not in s.b: s.b+=s.k.recv(4096)
        s.b=s.b.split(b'\r\n\r\n',1)[1]; s.i=0; time.sleep(.6)
    def rd(s,n):
        while len(s.b)<n: s.b+=s.k.recv(65536)
        r,s.b=s.b[:n],s.b[n:]; return r
    def call(s,m,**a):
        s.i+=1; d=json.dumps(dict(id=s.i,method=m,params=a)).encode(); h=b'\x81'+(bytes([0x80|len(d)]) if len(d)<126 else b'\xfe'+struct.pack('>H',len(d)))+b'\0\0\0\0'; s.k.sendall(h+d)
        while True:
            _,l=s.rd(2); l&=127
            if l==126: l=struct.unpack('>H',s.rd(2))[0]
            elif l==127: l=struct.unpack('>Q',s.rd(8))[0]
            r=json.loads(s.rd(l))
            if r.get('id')==s.i: return r.get('result',r)
    def m(s,t,x,y,**a): s.call('Input.dispatchMouseEvent',type=t,x=x,y=y,**a)
    def move(s,x,y): s.m('mouseMoved',x,y); time.sleep(.05)
    def click(s,x,y,n=1): s.m('mousePressed',x,y,button='left',clickCount=n); s.m('mouseReleased',x,y,button='left',clickCount=n); time.sleep(.05)
    def wheel(s,x,y,dy): s.m('mouseWheel',x,y,deltaX=0,deltaY=dy); time.sleep(.4)
    def key(s,k):
        t={'text':k} if len(k)==1 else {}
        vk={'Tab':9,'Enter':13,'Backspace':8,'Home':36,'End':35,'PageDown':34,'PageUp':33,'ArrowDown':40,'ArrowUp':38}.get(k,ord(k[0].upper()))
        if k=='Enter': t={'text':'\r'}
        s.call('Input.dispatchKeyEvent',type='keyDown',key=k,code=k,windowsVirtualKeyCode=vk,**t); s.call('Input.dispatchKeyEvent',type='keyUp',key=k,code=k,windowsVirtualKeyCode=vk); time.sleep(.05)
    def eval(s,e): r=s.call('Runtime.evaluate',expression=e,returnByValue=True); return r.get('result',{}).get('value',r)
    def shot(s,f): open(f,'wb').write(base64.b64decode(s.call('Page.captureScreenshot',format='png')['data']))
    def close(s): s.k.close(); s.p.terminate(); s.p.wait(); subprocess.run(['rm','-rf',s.dir])
