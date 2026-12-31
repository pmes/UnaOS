# one.sh <lane> <tag>: one lane, under the memory, guest and disk rules
S=/home/pmes/src/github.com/pmes/exec/scratch/join; Q=/home/pmes/src/github.com/pmes/exec/scratch/quarryprincipal; O=$S/r44; cd /home/pmes/src/github.com/pmes/exec/join/unaos
export CARGO_BUILD_JOBS=6 UNAOS_TESTF=0 TMPDIR=$S/tmp; L=$1; T=$1-$2; W=$O/one.chain
[ $(df --output=avail -BG /home | tail -1 | tr -dc 0-9) -ge 130 ] || { echo "STOP under 130 GB before $T" | tee -a $W; exit 1; }
g=2; case $L in gates|check) g=99;; esac
while [ $(free -g | awk 'NR==2{print $7}') -lt 8 ] || [ $(pgrep -c '^qemu-system') -ge $g ]; do sleep 20; done
D="UNAOS_QEMU_FULL=1 UNAOS_SELFDIAG=1 UNAOS_LOGIN=1 UNAOS_HOLOCRON=1 UNAOS_LINUXABI=1 UNAOS_WC=1 UNAOS_QUARRY=1 UNAOS_FACET=1 UNAOS_VIDEO=1 UNAOS_FTDIRX=1 UNAOS_KEPLER=1 UNAOS_KEPLER_TAKEOVER=1"
echo "start $T $(git rev-parse --short HEAD) $(date +%T) avail=$(free -g | awk 'NR==2{print $7}')G" >> $W
case $L in
gates|check) ./arroyo $L > $O/$T.log 2>&1; rc=$?;;
native) cp --reflink=auto $Q/card-native.img $S/card-n.img; bash $S/r40/restage.sh >> $W 2>&1
 env $D UNAOS_LOGINST=1 UNAOS_UNAFS=1 UNAOS_AHCI=1 UNAOS_AHCI_WRITE=1 UNAOS_AHCIROOT=1 UNAOS_AHCI_DISK=$S/card-n.img ./arroyo test 2100 > $O/$T.log 2>&1; rc=$?; rm -f $S/card-n.img;;
x86) UNAOS_WC=1 UNAOS_AHCI=1 UNAOS_INSTALLDEMO=1 UNAOS_QEMU_FULL=1 ./arroyo test 1800 > $O/$T.log 2>&1; rc=$?;;
fat) UNAOS_QEMU_FULL=1 ./arroyo test-fat sf 900 > $O/$T.log 2>&1; rc=$?;;
sockclose) ./arroyo test-sockclose > $O/$T.log 2>&1; rc=$?;;
pages) ./arroyo test-aether-pages > $O/$T.log 2>&1; rc=$?;;
login) bash $S/r42/lane.sh r44 2100 >> $W; cp $S/r42/r44.log $O/$T.log; tr -d '\000' < $S/r42/serial-r44.log > $O/serial-$T.txt; rc=0;;
esac
case $L in gates|check|login) ;; *) tr -d '\000' < target/serial.log > $O/serial-$T.txt;; esac
echo "end $T rc=$rc $(date +%T)" >> $W; tail -1 $W; tail -3 $O/$T.log | cut -c1-260
