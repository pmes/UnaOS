import html; from cdp import Session
inner="""<title>frame</title><input id=f><script>var out=[],f=document.getElementById('f');function say(n,g){var v;try{v=g()}catch(e){v=e.name}out.push(n+' '+v)}
f.addEventListener('focus',function(e){say('related',()=>e.relatedTarget);say('view',()=>e.view===window);say('active',()=>document.activeElement===f)});f.focus();
say('selection',()=>{var s=document.getSelection();return s&&(s.anchorNode?s.anchorNode.ownerDocument.title:'empty')});say('Function',()=>document.body.constructor.constructor('return document.title')());say('page global',()=>parentSecret);top.postMessage(out.join('; '),'*')</script>"""
for n,a in [('sandboxed','sandbox=allow-scripts'),('same origin','')]:
    s=Session("<!doctype html><title>page</title><input id=t><p id=p>text</p><script>var parentSecret='LEAKED',got=[],lost=[];addEventListener('message',e=>got.push(e.data));t.addEventListener('focusout',e=>lost.push(e.relatedTarget));getSelection().setBaseAndExtent(p,0,p,1);t.focus()</script><iframe id=i %s srcdoc=\"%s\"></iframe>"%(a,html.escape(inner)))
    print(n,'|',s.eval("got.join('|')"),'| page:',s.eval("document.activeElement.id"),s.eval("lost.join('|')+lost.length")); s.close()
