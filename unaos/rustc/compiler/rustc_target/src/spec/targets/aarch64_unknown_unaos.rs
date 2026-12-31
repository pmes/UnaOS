use crate::spec::{Arch, Cc, LinkerFlavor, Lld, Target, TargetMetadata, TargetOptions, base};

pub(crate) fn target() -> Target {
    let mut base = base::unaos::opts();
    base.features = "+v8a".into();
    base.max_atomic_width = Some(128);
    base.disable_redzone = true;

    base.pre_link_args = TargetOptions::link_args(
        LinkerFlavor::Gnu(Cc::No, Lld::No),
        &[
            // Enable the Cortex-A53 errata 843419 mitigation by default
            "--fix-cortex-a53-843419",
            // Where the kernel puts a program. The size of its stack is read from the `PT_GNU_STACK`
            // header.
            "--image-base=0x7840200000",
            "-z",
            "max-page-size=0x1000",
            "-z",
            "stack-size=0x100000",
        ],
    );

    Target {
        llvm_target: "aarch64-unknown-none-elf".into(),
        metadata: TargetMetadata {
            description: Some("ARM64 UnaOS".into()),
            tier: Some(3),
            host_tools: Some(false),
            std: Some(true),
        },
        pointer_width: 64,
        data_layout: "e-m:e-p270:32:32-p271:32:32-p272:64:64-i8:8:32-i16:16:32-i64:64-i128:128-n32:64-S128-Fn32".into(),
        arch: Arch::AArch64,
        options: base,
    }
}
