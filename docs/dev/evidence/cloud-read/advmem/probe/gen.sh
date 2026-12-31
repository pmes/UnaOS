#!/bin/bash
# Copies the REAL sources of the tree into the harness; every change made to them is a sed line here.
T=/home/user/exec/advmem/unaos/crates/kernel/src; L=$T/arch/x86_64/linuxabi; H=/root/unaos-bench/scratch/cloud/wave36/advmem/harn/src
cp $T/frames.rs $H/frames.rs; cp $T/usermem.rs $H/usermem.rs
cp $L/vm.rs $L/oom.rs $H/linuxabi/
sed 's/core::arch::asm!("invlpg.*$/let _ = va;/' $L/cow.rs > $H/linuxabi/cow.rs       # a privileged instruction
# mod.rs: the constants, AddrSpace whole, LinuxProc
{ cat /root/unaos-bench/scratch/cloud/wave36/advmem/linuxabi_head.rs; sed -n "88,102p;108,500p" $L/mod.rs; echo "impl AddrSpace { pub fn tables_n(&self) -> usize { self.tables.get() } }"; } > $H/linuxabi/mod.rs
# proc.rs: ProcInfo, InCall, the table, make_info, gc
{ cat /root/unaos-bench/scratch/cloud/wave36/advmem/proc_head.rs; sed -n '16,142p;240,310p' $L/proc.rs; } > $H/linuxabi/proc.rs
