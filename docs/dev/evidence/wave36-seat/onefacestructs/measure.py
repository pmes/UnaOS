# READ-ONLY measurement for ONEFACE-STRUCTS: what an extended scan would newly flag at this tip. Imports the gate, changes nothing.
import importlib.util, os, re, sys, collections
R='/home/user/exec/striahostroads'
spec=importlib.util.spec_from_file_location('of', R+'/unaos/scripts/oneface-check.py'); of=importlib.util.module_from_spec(spec); spec.loader.exec_module(of)
lex=of.lexer(R)
apps=of.parse_registry(open(R+'/unaos/scripts/oneface.registry').read())
files,crate_of=of.tree(R,apps)
base=of.load_baseline(R+'/unaos/scripts/oneface.baseline')
old,_,_=of.scan(files,crate_of,apps,lex)
TYPE=re.compile(r'\b(struct|enum|union|trait|type)\s+([A-Za-z_][A-Za-z0-9_]*)')
PUBTYPE=re.compile(r'\bpub\s+(struct|enum|union|trait|type)\s+([A-Za-z_][A-Za-z0-9_]*)')
def pub_types_in(text):
    out=[]
    for _,kind,body in lex(text):
        if kind=='code':
            for m in PUBTYPE.finditer(body): out.append((m.group(1),m.group(2)))
    return out
def types_in(text):
    out=[]
    for _,kind,body in lex(text):
        if kind=='code':
            for m in TYPE.finditer(body): out.append((m.group(1),m.group(2)))
    return out
# (a) the registry-word rules with types added to DECL
of.DECL=re.compile(r'\b(?:(?:const|static)\s+(?:mut\s+)?([A-Za-z_][A-Za-z0-9_]*)\s*:|fn\s+([A-Za-z_][A-Za-z0-9_]*)|(?:struct|enum|union|trait|type)\s+([A-Za-z_][A-Za-z0-9_]*))')
of_facts=of.facts
def facts2(text,lex):
    decls,idents,strs=[],set(),[]
    for _,kind,body in lex(text):
        if kind=='code':
            for m in of.DECL.finditer(body): decls.append(m.group(1) or m.group(2) or m.group(3))
            idents.update(of.IDENT.findall(body))
        else: strs.append(body)
    head='\n'.join(text.split('\n')[:40]); m=of.CHARTER.search(head)
    return decls,idents,strs,(m.group(1).strip() if m else None)
of.facts=facts2
new_a,nk,nd=of.scan(files,crate_of,apps,lex)
print('(a) registry words over fn/const/static + struct/enum/union/trait/type: findings', len(new_a), 'was', len(old), 'kernel_decls', nd)
for k in sorted(set(new_a)-set(old)): print('   A+', k)
# (b) rule 3: a type declared in the app's scope outside its core whose name the core declares as a type
for app,a in apps.items():
    if a['core']=='owed': print(app,'core owed: rule 3 n/a'); continue
    core_types=collections.defaultdict(list)
    for root,dirs,fs in os.walk(R+'/'+a['core']+'/src'):
        dirs[:]=[d for d in dirs if d!='target' and not d.startswith('.')]
        for f in fs:
            if f.endswith('.rs') and f!='tests.rs':
                p=os.path.join(root,f)
                for k,n in pub_types_in(open(p,errors='replace').read()): core_types[n].append((os.path.relpath(p,R),k))
    print(f'(b) {app}: core {a["core"]} declares {len(core_types)} type names')
    hits=[]; kh=[]
    for rel in sorted(files):
        in_scope=any(rel==s or rel.startswith(s.rstrip('/')+'/') for s in a['scope'])
        in_k=rel.startswith(of.KERNEL+'/')
        if not in_scope and not in_k: continue
        if rel.startswith(a['core'].rstrip('/')+'/'): continue
        ts=types_in(files[rel])
        if in_k:
            _,idents,_,owner=facts2(files[rel],lex)
            if not (owner==a['charter'] or of.core_ident(a['core']) in idents): continue
        for k,n in ts:
            if n in core_types:
                (kh if in_k else hits).append((rel,k,n,core_types[n][0]))
    print(f'    rings (scope) new: {len(hits)}')
    for h in hits: print('   B+', h[0], h[1], h[2], '| core:', h[3][0], h[3][1])
    print(f'    kernel tied files new: {len(kh)}')
    for h in kh: print('   K+', h[0], h[1], h[2], '| core:', h[3][0], h[3][1])
