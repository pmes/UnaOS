SHOW="""<script>function say(x){top.postMessage(String(x),'*')}
function look(n,w){var d=w.document,o=[];
 for(const [k,f] of Object.entries({URL:()=>d.URL,documentURI:()=>d.documentURI,href:()=>w.location.href,baseURI:()=>d.baseURI,element:()=>d.documentElement.baseURI,referrer:()=>d.referrer,origin:()=>w.origin,name:()=>w.name,anc:()=>[...(w.location.ancestorOrigins||[])].join(','),
  a:()=>{var a=d.createElement('a');a.href='rel';return a.href},img:()=>{var a=d.createElement('img');a.src='rel.png';return a.src},form:()=>{var a=d.createElement('form');return a.action},newurl:()=>new w.Request('rel').url,secure:()=>w.isSecureContext,
  perf:()=>w.performance.getEntriesByType('navigation').map(e=>e.name).join()+'/'+w.performance.getEntriesByType('resource').map(e=>e.name).join()})){try{o.push(k+'='+f())}catch(e){o.push(k+'!'+e.name)}}
 say(n+': '+o.join(' ; '))}
</script>"""
PAGES['/f']=SHOW+"""<iframe id=e></iframe><iframe id=s srcdoc="<iframe id=g></iframe><iframe id=h srcdoc='x'></iframe>"></iframe><iframe id=b src='about:blank#x'></iframe><iframe id=bl></iframe><img src=/img?x><script>
look('the frame',window);look('empty',e.contentWindow);bl.src=URL.createObjectURL(new Blob(['x'],{type:'text/html'}));
setTimeout(()=>{look('srcdoc',s.contentWindow);look('empty in srcdoc',s.contentDocument.getElementById('g').contentWindow);look('srcdoc in srcdoc',s.contentDocument.getElementById('h').contentWindow);look('about:blank#x',b.contentWindow);look('blob',bl.contentWindow);
 s.contentWindow.eval("fetch('/n-from-srcdoc')");e.contentWindow.eval("fetch('/n-from-empty')");var i=s.contentDocument.createElement('iframe');i.src='/n-frame-of-srcdoc';s.contentDocument.body.append(i);var w=e.contentDocument.createElement('iframe');w.src='/n-frame-of-empty';e.contentDocument.body.append(w)},300)</script>"""
PAGES['/own']=PAGES['/f']
for n,h,extra in (('another site',B,''),('the page\'s origin',A,''),('another site, no-referrer',B,"referrerpolicy=no-referrer"),('another site, unsafe-url',B,"referrerpolicy=unsafe-url")):
    PAGES['/p']="<script>var out=[];onmessage=e=>out.push(e.data)</script><iframe %s name=given style='width:600px;height:300px' src='%s/f'></iframe>"%(extra,h)
    LOG.clear(); s.call('Page.navigate',url=A+'/p?secret=path'); time.sleep(1.5)
    print('## a frame of',n); print('  '+str(s.eval("out.join('\\n')")).replace(str(P),'P').replace('\n','\n  '))
    for l in LOG: print('  asked'+l.replace(str(P),'P'))
for n,src in (("sandboxed srcdoc","srcdoc=\"%s\""),("data:","src=\"data:text/html,%s\"")):
    inner=PAGES['/f'].replace('"','&quot;') if 'srcdoc' in n else urllib.parse.quote(PAGES['/f'])
    PAGES['/p']="<script>var out=[];onmessage=e=>out.push(e.data)</script><iframe sandbox='allow-scripts' "+(src%inner)+"></iframe>"
    LOG.clear(); s.call('Page.navigate',url=A+'/p?secret=path'); time.sleep(1.2); print('## a frame,',n); print('  '+str(s.eval("out.join('\\n')")).replace(str(P),'P').replace('\n','\n  ')[:3000])
