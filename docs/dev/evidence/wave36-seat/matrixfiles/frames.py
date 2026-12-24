#!/usr/bin/env python3
"""frames.py <what>...: the real matrix-view on an Xvfb of its own; pictures for Peter."""
import os,subprocess,sys,shutil,time,random,struct
from PIL import Image,ImageDraw
D='/root/unaos-bench/scratch/cloud/wave36/matrixfiles'; R='/home/user/exec/thumbmore'
OUT=R+'/docs/dev/evidence/wave36-seat/matrixfiles/frames'; W=D+'/shots'
BIN='/root/unaos-bench/scratch/cloud/wave36/tgt-matrixfiles/release/matrix-view'
class Win:
    def __init__(s,folder,size=(900,600)):
        s.x=subprocess.Popen(['Xvfb','-displayfd','1','-screen','0','%dx%dx24'%size,'-nolisten','tcp'],stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True)
        d=':'+s.x.stdout.readline().strip(); e=dict(os.environ,DISPLAY=d)
        s.p=subprocess.Popen(['python3',R+'/vessels/matrix-view/tests/xdrive.py'],env=e,stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True); assert s.p.stdout.readline().strip()=='ready'
        run=W+'/run'; os.makedirs(run,exist_ok=True); os.chmod(run,0o700)
        e.update(GDK_BACKEND='x11',GSK_RENDERER='cairo',GTK_A11Y='none',GIO_USE_VFS='local',DBUS_SESSION_BUS_ADDRESS='disabled:',HOME=W+'/home',XDG_RUNTIME_DIR=run,XDG_CONFIG_HOME=W+'/home')
        s.w=subprocess.Popen([BIN,folder,'--size','%dx%d'%size],env=e,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        time.sleep(3)
    def do(s,*orders):
        for o in orders:
            if isinstance(o,(int,float)): time.sleep(o); continue
            s.p.stdin.write(o+'\n'); s.p.stdin.flush(); assert s.p.stdout.readline().strip()=='ok',o; time.sleep(.12)
    def shot(s,name):
        s.do('shot '+W+'/s.ppm'); Image.open(W+'/s.ppm').save(OUT+'/'+name+'.png',optimize=True); print(name,flush=True)
    def still(s,name):
        last=None
        for _ in range(60):
            s.do('shot '+W+'/s.ppm'); b=open(W+'/s.ppm','rb').read()
            if b==last: break
            last=b; time.sleep(.4)
        s.shot(name)
    def end(s):
        for p in (s.w,s.p,s.x): p.kill(); p.wait()
def photo(p,seed,size=(800,600)):
    r=random.Random(seed); im=Image.new('RGB',size); d=ImageDraw.Draw(im); w,h=size
    a,b=[tuple(r.randrange(60,240) for _ in range(3)) for _ in range(2)]
    for y in range(h): d.line([(0,y),(w,y)],fill=tuple(int(a[i]+(b[i]-a[i])*y/h) for i in range(3)))
    for k in range(4): x=r.randrange(w); d.polygon([(x-w//3,h),(x,h//3+r.randrange(h//3)),(x+w//3,h)],fill=tuple(int(c*(.3+.1*k)) for c in b))
    d.ellipse([w*3//4,h//8,w*3//4+h//6,h//8+h//6],fill=(255,240,200)); im.save(p,quality=88)
def tag(title,src,dst):
    mp3=open(src,'rb').read(); own=10+sum((c&127)<<(7*(3-i)) for i,c in enumerate(mp3[6:10])); t=b'\0'+title.encode('latin1'); f=b'TIT2'+struct.pack('>I',len(t))+b'\0\0'+t; n=len(f)
    open(dst,'wb').write(b'ID3\3\0\0'+bytes((n>>(7*(3-i)))&127 for i in range(4))+f+mp3[own:])
def pictures():
    p=W+'/home/Pictures'; shutil.rmtree(p,True); os.makedirs(p)
    for n in ('Copies','Trip'): os.mkdir(p+'/'+n)
    for i,n in enumerate(['beach.jpg','garden.jpg','harbour.jpg','kitchen.jpg','mountain.jpg','old roof.jpg']): photo(p+'/'+n,i+3)
    for i in range(3): photo(p+f'/Trip/day {i+1}.jpg',i+40)
    for n in ('beach.jpg','garden.jpg'): photo(p+'/Copies/'+n,99)
    open(p+'/notes.txt','w').write('Thursday\n- call about the tap\n'); return p
def main(what):
    shutil.rmtree(W,True); os.makedirs(W+'/home'); os.makedirs(OUT,exist_ok=True)
    if 'keys' in what:
        w=Win(pictures()); w.do('key Down','key Down','key Down','key Control_L+Down','key Control_L+Down','key space','key Control_L+Down',1); w.still('1-chosen-and-where-the-keys-are')
        w.do('key F1',1); w.still('2-every-key'); w.do('key Escape','key Escape','key Escape','key Home','key Down','key Down','key F2',.5); w.still('3-writing-a-name')
        w.do('key Escape','key Control_L+Shift_L+n',.7); w.still('4-a-new-folder'); w.do('key Escape',.5,'key Control_L+z',.7); w.end()
    if 'copy' in what:
        w=Win(pictures()); w.do('key Home','key Down','key Down','key Shift_L+Down','key Shift_L+Down','key Control_L+c',.6); w.still('5-copied'); w.do('key Home','key Return',1,'key Control_L+v',1); w.still('6-names-that-are-taken')
        w.do('key Return',2); w.still('7-both-are-kept'); w.end()
        p=pictures(); os.mkdir(p+'/Many')
        for i in range(12000): open(p+f'/Many/photo {i:05}.dat','wb').write(b'x'*30000)
        w=Win(p); w.do('key Home','key Down','key Control_L+x','key Control_L+c',.3,'key Home','key Return',.6,'key Control_L+v',.5); w.shot('8-copying'); time.sleep(6); w.end()
    if 'cards' in what:
        p=W+'/home/Films'; shutil.rmtree(p,True); os.makedirs(p); shutil.copy(D+'/holiday.mp4',p+'/holiday.mp4'); V=R+'/unaos/libs/media/audio_core/tests/vectors/'
        shutil.copy(V+'aac/chromium-bear-640x360-a_frag.mp4',p+'/bear.mp4'); tag('Evening by the Harbour',V+'lossy/chromium-bear-audio-10s-CBR-has-TOC.mp3',p+'/song.mp3'); shutil.copy(V+'flac/subset-38.flac',p+'/recording.flac')
        w=Win(p); w.do(3)
        for y,n in ((67,'9-the-card-of-a-film'),(121,'10-the-card-of-a-sound')): w.do('move 60 %d'%y,3); w.still(n)
        w.end()
    if 'size' in what:
        p=W+'/home/Everything'; shutil.rmtree(p,True)
        for a in range(40):
            for b in range(20):
                q=p+f'/part {a+1:02}/box {b+1:02}'; os.makedirs(q)
                for c in range(60): open(q+f'/{c:02}.dat','wb').write(b'x'*(4096*(1+a//4+b//8)))
        w=Win(p); w.do('key u',12); w.still('11-by-size-every-large-folder-open'); w.end(); shutil.rmtree(p,True)
main(sys.argv[1:])
