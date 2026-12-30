# the native lane's card (the scratch copy only): the branch's own programs, system files and type registry, laid as
# `arroyo` lays a card (esp_x86_unafs_card), and the login card's one account in the store of a native root
set -e
R=/home/pmes/src/github.com/pmes/exec; S=$R/scratch/join; J=$R/join; C=$S/card-n.img; P=$S/part-n.img; U=$J/target/debug/unafs; T=$J/unaos/target
st=$S/r40/st; rm -rf $st; mkdir -p $st/acct
mcopy -n -i $R/scratch/quarryprincipal/sdcard-users.img ::/USERS.DAT $st/acct/USERS.DAT
dd if=$C of=$P bs=1M skip=129 count=4096 conv=sparse status=none
for p in "$T/x86_64_esp/APPS:/apps" "$T/x86_64_data/APPS:/apps" "$T/x86_64_esp/LIB:/lib" "$T/x86_64_esp/system:/system" "$T/x86_64_data/system:/system" "$st/acct:/system"; do
 s=${p%:*}; [ -d "$s" ] || continue; $U put "$s" "${p##*:}" -i $P | tail -1; done
$U filetypes -i $P | tail -1
$U attr-set /system/USERS.DAT owner '"kernel"' -i $P >/dev/null   # an account of this machine, as its own kernel stores it
for t in /apps /lib /system; do $U ls -p $t -i $P >/dev/null 2>&1 && $U attr-set $t owner '"system"' -i $P >/dev/null; done
$U ls -p /system -i $P | tail -20
dd if=$P of=$C bs=1M seek=129 conv=notrunc status=none
rm -f $P; echo "restaged elessar=$(sha256sum < $T/x86_64_data/APPS/ELESSAR.ELF | cut -c1-16)"
