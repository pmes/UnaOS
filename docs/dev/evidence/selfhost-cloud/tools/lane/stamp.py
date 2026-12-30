# stamp.py <bin>: fill hand.tsv's fingerprints and lines from the lane's own messages (after a human read the code)
import re,subprocess,sys
h='tools/una-lane/hand.tsv'
r=subprocess.run([sys.argv[1],'table'],capture_output=True,text=True)
rest=[];s=open(h).read().split('\n');rows={l.split('\t')[0]:i for i,l in enumerate(s) if '\t' in l}
for l in r.stderr.split('\n'):
    m=re.match(r"\s+(\S+):(\d+): .* changed since hand.tsv `([^`]*)` was written \((\S+) -> ([0-9a-f]+)\)",l)
    if m:
        c=s[rows[m[3]]].split('\t');c[2]=f'{m[1]}:{m[2]}';c[4]=m[5];s[rows[m[3]]]='\t'.join(c)
    elif l.strip(): rest.append(l)
open(h,'w').write('\n'.join(s));print('\n'.join(rest) or r.stdout)
