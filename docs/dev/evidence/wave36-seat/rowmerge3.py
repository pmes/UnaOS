# rowmerge3.py <base> <arc>: word-level 3-way merge of handlers.md L90 (ours = HEAD, base..arc = theirs). Exit 1 on conflict.
import subprocess,sys,tempfile,os
g=lambda r:subprocess.run(['git','show',r+':docs/dev/blueprint/handlers.md'],capture_output=True,text=True).stdout
H=g('HEAD').split('\n'); rows={'o':H[89],'b':g(sys.argv[1]).split('\n')[89],'t':g(sys.argv[2]).split('\n')[89]}
d=tempfile.mkdtemp(dir=os.environ.get('TMPDIR','/root/unaos-bench/scratch/cloud/wave36/tmp'))
for k,v in rows.items(): open(f'{d}/{k}','w').write(v.replace(' ','\n')+'\n')
r=subprocess.run(['git','merge-file','-p',f'{d}/o',f'{d}/b',f'{d}/t'],capture_output=True,text=True)
if r.returncode!=0 or '<<<<<<<' in r.stdout: print('rowmerge3 conflict rc',r.returncode); sys.exit(1)
row=r.stdout.rstrip('\n').replace('\n',' ')
H[89]=row; open('docs/dev/blueprint/handlers.md','w').write('\n'.join(H))
print('rowmerge3 ok lines',len(H),'balance',row.count('(')-row.count(')'),'grew',len(row)-len(rows['o']))
