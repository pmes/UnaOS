import subprocess, os, hashlib, html
d=os.path.dirname(os.path.abspath(__file__))
HEAD="<!doctype html><style>body { margin: 8px; font: 14px sans-serif } * { caret-color: transparent }</style>"
rows=[("value","<input id=f placeholder=p>","f.value='set'"),("textarea","<textarea id=f></textarea>","f.value='one\\ntwo'"),("password","<input type=password id=f>","f.value='abc'"),
("colour","<input type=color id=f>","f.value='#ff0000'"),("checkbox","<input type=checkbox id=f>","f.click()"),("select","<select id=f><option>one<option>two</select>","f.value='two'"),
("canvas","<canvas id=f width=90 height=40></canvas>","var x=f.getContext('2d');x.fillStyle='red';x.fillRect(5,5,50,20)"),
("focus","<input id=f value=ab>","f.focus()"),("selection","<input id=f value=abcd>","f.focus();f.setSelectionRange(1,3)"),
("css-focus","<style>:focus{background:yellow}</style><input id=f value=ab>","f.focus()"),("css-checked","<style>:checked + p{color:red}</style><input type=checkbox id=f><p>x</p>","f.click()"),
("css-indeterminate","<style>:indeterminate + p{color:red}</style><input type=checkbox id=f><p>x</p>","f.indeterminate=true"),
("css-placeholder","<style>:placeholder-shown + p{color:red}</style><input placeholder=p id=f><p>x</p>","f.value='a'"),("css-invalid","<style>:invalid + p{color:red}</style><input required id=f><p>x</p>","f.value='a'"),
("typed","<input id=f placeholder=p>","f.focus();d.execCommand('insertText',false,'abW')")]
def shot(name,page):
    p=f"{d}/{name}.html"; open(p,'w').write(page)
    subprocess.run(["google-chrome","--headless","--no-sandbox","--disable-gpu","--hide-scrollbars","--window-size=800,600","--virtual-time-budget=3000",f"--screenshot={d}/{name}.png","file://"+p],stderr=subprocess.DEVNULL,stdout=subprocess.DEVNULL,cwd=d)
    return subprocess.run(['convert',f'{d}/{name}.png','-depth','8','rgb:-'],capture_output=True).stdout
for n,c,j in rows:
    a=shot(n+"-p",HEAD+c+f"<script>onload=()=>{{var d=document,f=d.getElementById('f');{j}}}</script>")
    z=shot(n+"-0",HEAD+c)
    b=shot(n+"-f","<!doctype html><style>body{margin:0}iframe{display:block;border:0;width:800px;height:600px}</style><iframe id=i srcdoc=\""+html.escape(HEAD+c)+f"\"></iframe><script>onload=()=>{{var d=document.getElementById('i').contentDocument,f=d.getElementById('f');{j}}}</script>")
    print(n,"page==frame",a==b,"changed",sum(a[i:i+3]!=z[i:i+3] for i in range(0,len(a),3)),len(a))
