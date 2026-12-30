# lane.sh <name> <seconds>: the login lane
S=/home/pmes/src/github.com/pmes/exec/scratch/join; Q=/home/pmes/src/github.com/pmes/exec/scratch/quarryprincipal; cd /home/pmes/src/github.com/pmes/exec/join/unaos
export CARGO_BUILD_JOBS=6 UNAOS_TESTF=0
D="UNAOS_QEMU_FULL=1 UNAOS_SELFDIAG=1 UNAOS_LOGIN=1 UNAOS_HOLOCRON=1 UNAOS_LINUXABI=1 UNAOS_WC=1 UNAOS_QUARRY=1 UNAOS_FACET=1 UNAOS_VIDEO=1 UNAOS_FTDIRX=1 UNAOS_KEPLER=1 UNAOS_KEPLER_TAKEOVER=1"
cp builder/fat-sf.img $S/usb3.img; cp $Q/sdcard-users.img target/sdcard.img
env UNAOS_QEMU_EXTRA="-drive if=none,id=stick3,format=raw,file=$S/usb3.img -device usb-storage,bus=xhci.0,drive=stick3" $D UNAOS_LOGINST=1 UNAOS_HDATONE=1 UNAOS_USB2=sf ./arroyo test $2 > $S/r42/$1.log 2>&1; echo "$1 rc=$? $(date +%T) $(df -h /home --output=avail | tail -1)"
cp target/serial.log $S/r42/serial-$1.log; cp $S/sdcard-before-r14.img target/sdcard.img; rm -f $S/usb3.img
