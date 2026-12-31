#!/bin/bash
# tools.sh <folder of the tools> <out>: every tool call of the card on one small staged tree, with output and exit code
B=$1; O=$2; R=/home/user/exec/selfcard; rm -rf $O; mkdir -p $O/t/{APPS,LIB/rustc/a,system/fonts,empty}; cd $O
for i in 1 2 3; do head -c $((i*5000)) /dev/zero | tr '\0' "$i" > t/APPS/P$i.ELF; done; : > t/LIB/none; seq 9000 > t/LIB/rustc/a/lib.so; echo f > t/system/fonts/A.ttf; ln -s /etc/passwd t/system/link
V=vol.img
r() { echo "\$ $*"; "$@" 2>&1; echo "rc=$?"; }
{ r $B/unafs init -p $V -s 64
  r $B/unafs put t/APPS /apps -i $V; r $B/unafs put t/APPS /apps -i $V; r $B/unafs put t/LIB /lib -i $V; r $B/unafs put t/system /system -i $V; r $B/unafs put t/empty /none/x -i $V
  r $B/unafs filetypes -i $V; r $B/unafs filetypes -i $V
  r $B/unafs attr-set /apps owner '"system"' -i $V
  r $B/mica jobs build --repo $R --img $V --into; r $B/mica jobs build --repo $R --img $V --into
  r $B/unafs ls -p / -i $V; r $B/unafs ls -p /jobs -i $V; r $B/unafs ls -p /system/filetypes -i $V
  r $B/mica jobs list --img $V claim; r $B/mica jobs next --img $V --repo $R; r $B/mica jobs verify --repo $R --img $V
  # refusals
  mkdir -p d1/P1.ELF; : > d1/P1.ELF/x; mkdir f; : > f/P1.ELF; mkdir -p t2/P1.ELF; r $B/unafs put f /lib/rustc -i $V; mkdir g; mkdir g/lib.so; r $B/unafs put g /lib/rustc/a -i $V; mkdir h; : > h/rustc; r $B/unafs put h /lib -i $V
  r $B/unafs put t/APPS /lib/none/x -i $V
  r $B/mica jobs build --repo /nonexistent --img $V
  head -c 3000000 /dev/urandom > big; mkdir k; for i in $(seq 30); do cp big k/$i; done; r $B/unafs put k /k -i $V
  r $B/unafs fsck -i $V
  r $B/mica jobs witness --repo $R
} > out.txt
$B/unafs --help | head -40 > /dev/null; $B/unafs dump --records -i $V > dump.txt 2>&1
rm -rf t k big d1 f g h t2
