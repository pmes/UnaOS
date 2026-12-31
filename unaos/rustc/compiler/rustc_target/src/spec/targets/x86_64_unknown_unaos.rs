use crate::spec::{Arch, Cc, LinkerFlavor, Lld, Target, TargetMetadata, TargetOptions, base};

pub(crate) fn target() -> Target {
    let mut base = base::unaos::opts();
    base.cpu = "x86-64".into();
    base.max_atomic_width = Some(64);
    base.disable_redzone = true;

    // The kernel's loader applies no relocations. A program is linked to run at the one address
    // where the kernel puts it, in whole pages, and the size of its stack is read from the
    // `PT_GNU_STACK` header.
    base.pre_link_args = TargetOptions::link_args(
        LinkerFlavor::Gnu(Cc::No, Lld::No),
        &[
            "--image-base=0x10000200000",
            "-z",
            "max-page-size=0x1000",
            "-z",
            "stack-size=0x100000",
        ],
    );

    Target {
        llvm_target: "x86_64-unknown-none-elf".into(),
        metadata: TargetMetadata {
            description: Some("x86_64 UnaOS".into()),
            tier: Some(3),
            host_tools: Some(false),
            std: Some(true),
        },
        pointer_width: 64,
        data_layout:
            "e-m:e-p270:32:32-p271:32:32-p272:64:64-i64:64-i128:128-f80:128-n8:16:32:64-S128".into(),
        arch: Arch::X86_64,
        options: base,
    }
}
