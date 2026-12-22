#!/bin/bash
# UNAFSCONTRACT5 mutation runner: each mutation on the scratch worktree, quick stage then the heavy stage if nothing red.
S=/home/pmes/src/github.com/pmes/exec/scratch/unafs5
W=$S/mut
export CARGO_TARGET_DIR=/home/pmes/src/github.com/pmes/exec/target-unafs5mut
export CARGO_BUILD_JOBS=4
OUT=$S/mut-summary.txt
echo "# worktree $W at $(git -C $W rev-parse --short HEAD) $(date -Is)" >> $OUT
cd $W || exit 1
for name in "$@"; do
  python3 -I $S/mutate5.py $W apply "$name" > /dev/null || { echo "== $name: APPLY-FAILED" >> $OUT; continue; }
  log=$S/mutlogs/$name-quick.log
  $S/waitok.sh 100000 > /dev/null
  cargo test --offline --release -p unafs --no-fail-fast \
    --test fault_kinds --test zz_review4_faults --test zz_review5_bench --test replace_review2 --test replace_review3 --test replace_logic --test contract_api \
    -- --test-threads=2 --skip fault_kinds_every --skip r4_inside --skip r4_big --skip r4_outside --skip _big_ --skip r4_result_ops > $log 2>&1
  rc=$?
  # N1's killer (added after the UNAFSCONTRACT5 pass, not run under it): the reviewer's at-risk-on-a-whole-volume test.
  echo "[runmut5] the reviewer's file: only r5_at_risk_is_answered_for_a_volume_that_is_whole here; r5_notlanded_after_a_version_drop_landed is never selected (excluded by name, seat ruling R-1)" >> $log
  cargo test --offline --release -p unafs --features review5-heavy --test zz_review5_faults -- --exact r5_at_risk_is_answered_for_a_volume_that_is_whole >> $log 2>&1
  red=$(grep -a '^test .* FAILED$' $log | sed 's/^test \(.*\) \.\.\. FAILED$/\1/' | tr '\n' ' ')
  if grep -a -q '^error\(\[E[0-9]*\]\)\?:' $log && [ -z "$red" ]; then
    echo "== $name: COMPILE-ERROR rc=$rc $(grep -a -m1 '^error' $log)" >> $OUT
  elif [ -n "$red" ]; then
    echo "== $name: RED (quick) :: $red" >> $OUT
  else
    log2=$S/mutlogs/$name-heavy.log
    $S/waitok.sh 100000 > /dev/null
    cargo test --offline --release -p unafs --no-fail-fast --features review5-heavy --test fault_kinds --test zz_review4_faults --test zz_review5_faults \
      -- --test-threads=2 fault_kinds_every r4_inside r4_result_ops r5_inside_contract_every r5_two_faults r5_result_ops r5_one_read_error > $log2 2>&1
    red2=$(grep -a '^test .* FAILED$' $log2 | sed 's/^test \(.*\) \.\.\. FAILED$/\1/' | tr '\n' ' ')
    if [ -n "$red2" ]; then
      echo "== $name: RED (heavy) :: $red2 :: $(grep -a 'TOTAL' $log2 | cut -c1-160 | tr '\n' ' ')" >> $OUT
    elif ! grep -a -q '^test result' $log2; then
      echo "== $name: HEAVY DID NOT RUN (see $log2)" >> $OUT
    else
      echo "== $name: SURVIVED (quick and heavy green)" >> $OUT
    fi
  fi
done
python3 -I $S/mutate5.py $W restore >> $OUT
echo ALLDONE >> $OUT
