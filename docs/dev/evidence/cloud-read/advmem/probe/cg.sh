#!/bin/bash
# Wait for load < 6, >= 6000 MB available and >= 5 GB free on /, then run cargo from the repo root, sealed.
while :; do
  l=$(awk '{print $1}' /proc/loadavg); a=$(free -m | awk 'NR==2{print $7}'); d=$(df -Pm / | awk 'NR==2{print $4}')
  if awk -v l="$l" 'BEGIN{exit !(l<6)}' && [ "$a" -ge 6000 ] && [ "$d" -ge 5000 ]; then break; fi
  sleep 15
done
echo "load-gate: load $l avail $a MB disk $d MB at $(date +%T)"
cd /root/unaos-bench/scratch/cloud/wave36/advmem/harn
export CARGO_TARGET_DIR=/root/unaos-bench/scratch/cloud/wave36/advmem/tgt CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=2 TMPDIR=/root/unaos-bench/scratch/cloud/wave36/advmem/tmp CARGO_NET_OFFLINE=true
exec timeout 3000 /root/unaos-bench/scratch/cloud/wave36/aetherwin/cr/sealed.sh cargo "$@"
