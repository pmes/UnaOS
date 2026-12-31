use crate::spec::{
    Cc, LinkerFlavor, Lld, Os, PanicStrategy, RelocModel, StackProbeType, TargetOptions,
};

pub(crate) fn opts() -> TargetOptions {
    TargetOptions {
        os: Os::UnaOs,
        exe_suffix: ".ELF".into(),
        linker: Some("rust-lld".into()),
        linker_flavor: LinkerFlavor::Gnu(Cc::No, Lld::Yes),
        panic_strategy: PanicStrategy::Abort,
        // The kernel's loader applies no relocations, so a program has one address where it runs.
        relocation_model: RelocModel::Static,
        stack_probes: StackProbeType::Inline,
        // The kernel does not set up a thread pointer, and starts no second thread in a program.
        has_thread_local: false,
        singlethread: true,
        ..Default::default()
    }
}
