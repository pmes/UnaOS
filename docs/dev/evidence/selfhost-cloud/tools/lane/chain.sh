S=/root/unaos-bench/scratch/cloud/wave36/selflane; H=$S/w/home/una; W2=path./dev/null,mkdir.write
$S/guard.sh builder builder-r --set rung7 --waive $W2
$S/guard.sh boot boot-r --set rung7 --waive $W2
$S/guard.sh kernel kern-r --set rung7 --waive $W2; sha256sum $H/target/x86_64-unaos/release/unaos-kernel
rm -rf $H/target; $S/guard.sh kernel kern-off --off; sha256sum $H/target/x86_64-unaos/release/unaos-kernel
