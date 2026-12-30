#!/bin/bash
# first.sh <date>: the first look: versions, the linker question, a proc-macro, a type error, threads. Every line of the loader's own ("ldrun:") would show.
. $(dirname $0)/env.sh; D=$1; T=$S/t/$D; w=$S/w/$D; mkdir -p $w; cp $R/unaos/libs/sys/ldso_core/fixtures/rustc/*.rs $w/; echo 'fn main() { let _x: u32 = "no"; }' > $w/bad.rs
m() { $K/mrun.sh $D $w "$@"; echo "   [rc=$?]"; }; short() { sed -E "s#$S/t/$D/##g; s#$S/##g" | cut -c1-230; }
L="-Clinker=rust-lld -Clinker-flavor=gnu-lld -Zunstable-options -Clink-self-contained=yes"
{ echo "== the loader's own probe"; $K/sealed.sh $S/bin/ldrun $T/dyn/hello x; echo "   [rc=$?]"; m rustc -vV; m cargo -vV
echo "== rustc, its objects"; $S/bin/ldrun --stats -L $T/dyn $T/sys/real/bin/rustc --version
echo "== hello, no linker named, none on PATH"; m rustc hello.rs -o h1
echo "== hello, no linker named, gcc on PATH: programs started"; (cd $w; $K/sealed.sh strace -f -e trace=execve,readlink -o $S/tr/h2.$D env -i PATH=/usr/bin:/bin HOME=$w $T/sys/bin/rustc hello.rs -o h2; grep -a 'execve(' $S/tr/h2.$D | grep -v ENOENT | sed -E 's/.*execve\("([^"]*)".*/  \1/'; echo "  /proc/self/exe read: $(grep -a -c 'proc/self/exe' $S/tr/h2.$D)"); $w/h2
echo "== hello, rust-lld named"; (export WRAP="/usr/bin/strace -f -e trace=execve,readlink -o $S/tr/h3.$D"; m rustc hello.rs -o h3 $L); grep -a 'execve(' $S/tr/h3.$D | grep -v ENOENT | sed -E 's/.*execve\("([^"]*)".*/  \1/'; echo "  /proc/self/exe read: $(grep -a -c 'proc/self/exe' $S/tr/h3.$D)"; $w/h3; file $w/h3 | cut -d, -f1,4-
echo "== a proc-macro, built and dlopened"; m rustc --crate-type proc-macro pm.rs $L -L $T/dyn; EXTRA=LDRUN_TRACE=1 m rustc user.rs --extern pm=libpm.so -o user $L; $w/user; readelf -lW $w/libpm.so | awk '$1=="TLS"{print "  its TLS:",$5,$6}'
echo "== a type error"; m rustc bad.rs 2>&1 | grep -v '^ *|\|^$'
echo "== -Zthreads=4"; m rustc -Zthreads=4 user.rs --extern pm=libpm.so -o u4 $L; $w/u4
echo "== RELRO while rustc runs"; $K/sealed.sh $K/relro.sh $D; } 2>&1 | short
