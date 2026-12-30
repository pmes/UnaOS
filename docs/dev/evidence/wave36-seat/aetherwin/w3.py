print('# addresses that are not of the web')
for u in ("data:text/html,<title>d</title>hi","javascript:alert(1)","file:///etc/hostname","about:blank","chrome://version","ftp://a.localhost/x","mailto:a@b"):
    for n,m,t in (('click _blank',click,'target=_blank'),('middle',mouse('middle'),''),('ctrl',mouse(mods=2),'')):
        case(f'{n} {u}',f'<a href="{u}" {t}>x</a>',m,.5)
    if u[0]!='j': case(f'open {u}',f"<button onclick=\"var w=window.open('{u.replace('<','&lt;')}');say(w===null?'null':'a window')\">x</button>",click,.5)
case('open javascript:',"<button onclick=\"var w=window.open('javascript:1');say(w===null?'null':'a window')\">x</button>",click)
F="<style>*{{margin:0}}button{{position:absolute;left:0;top:0;width:200px;height:60px}}</style><form method=post action='{act}' target='{t}' {more}><input type=hidden name=a value='1 2'><button>x</button></form>"
print('# POST forms in a frame. /r307, /r303 redirect to /n; /nxfo refuses to be framed')
RED={'/r307':307,'/r303':303}
old=H.do
def do(s,body=b''):
    u=urllib.parse.urlparse(s.path)
    if u.path in RED:
        LOG.append('  %s %s cookies=%s origin=%s body=%s'%(s.command,s.path,s.headers.get('Cookie'),s.headers.get('Origin'),body.decode())); s.send_response(RED[u.path]); s.send_header('Location',(B if 'b=1' in (u.query or '') else A)+'/n'); s.send_header('Content-Length','0'); s.end_headers(); return
    if u.path=='/nxfo':
        LOG.append('  %s %s cookies=%s origin=%s site=%s body=%s'%(s.command,s.path,s.headers.get('Cookie'),s.headers.get('Origin'),s.headers.get('Sec-Fetch-Site'),body.decode())); b=b"<script>navigator.sendBeacon('/say?shown')</script>"; s.send_response(200); s.send_header('Content-Type','text/html'); s.send_header('X-Frame-Options','DENY'); s.send_header('Content-Length',str(len(b))); s.end_headers(); s.wfile.write(b); return
    old(s,body)
H.do=do
def frame(h,act,t,more='',box=''):
    PAGES['/f']=F.format(act=act,t=t,more=more); return f"<iframe {box} name=me src='{h}/f'></iframe>"
two="<iframe name=kid style='top:200px'></iframe>"
for n,h in (('of the page',A),('foreign',B)):
    for t in ('','_top','_blank','kid'):
        for m,a in (('page site',A),('other site',B)):
            case(f'frame {n}, target={t or "itself"}, to the {m}',frame(h,a+'/n',t)+(two if t=='kid' else ''),click)
case('307 across sites, itself',frame(A,A+'/r307?b=1',''),click)
case('303 across sites, itself',frame(A,A+'/r303?b=1',''),click)
case('307, _top',frame(B,B+'/r307',"_top"),click)
case('X-Frame-Options DENY, itself',frame(A,A+'/nxfo',''),click)
case('X-Frame-Options DENY, _top',frame(B,A+'/nxfo','_top'),click)
case('sandbox allow-forms, itself',frame(A,A+'/n','',box="sandbox='allow-forms'"),click)
case('sandbox allow-forms, _top',frame(A,A+'/n','_top',box="sandbox='allow-forms'"),click)
case('sandbox allow-forms allow-top-navigation, _top',frame(A,A+'/n','_top',box="sandbox='allow-forms allow-top-navigation'"),click)
case('sandbox allow-forms, _blank',frame(A,A+'/n','_blank',box="sandbox='allow-forms'"),click)
case('sandbox allow-popups, _blank (no allow-forms)',frame(A,A+'/n','_blank',box="sandbox='allow-popups'"),click)
case('text/plain, _blank',frame(A,A+'/n','_blank','enctype=text/plain'),click)
case('_blank rel=opener',frame(A,A+'/n','_blank','rel=opener'),click)
case('ctrl click on the button',frame(A,A+'/n',''),mouse(mods=2))
case('middle click on the button',frame(A,A+'/n',''),mouse('middle'))
PAGES['/fs']=f"<form id=f method=post action='{A}/n' target=_top><input name=a value=1></form><script>setTimeout(()=>f.submit(),200)</script>"
case('foreign frame, _top by script with no act',f"<iframe src='{B}/fs'></iframe>",nothing)
PAGES['/fs']=PAGES['/fs'].replace('_top','_blank')
case('foreign frame, _blank by script with no act',f"<iframe src='{B}/fs'></iframe>",nothing)
print('# the page itself')
for t in ('','_blank'):
    case(f'page, target={t or "itself"}, to another site',F.format(act=B+'/n',t=t,more=''),click)
case('GET form, _blank',F.format(act=B+'/n',t='_blank',more='').replace('post','get'),click)
