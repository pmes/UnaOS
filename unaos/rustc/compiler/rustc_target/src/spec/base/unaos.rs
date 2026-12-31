use crate::spec::{Cc, LinkerFlavor, Lld, Os, PanicStrategy, StackProbeType, TargetOptions};

pub(crate) fn opts() -> TargetOptions {
    TargetOptions {
        os: Os::UnaOs,
        exe_suffix: ".ELF".into(),
        linker: Some("rust-lld".into()),
        linker_flavor: LinkerFlavor::Gnu(Cc::No, Lld::Yes),
        panic_strategy: PanicStrategy::Abort,
        stack_probes: StackProbeType::Inline,
        // The kernel does not set up a thread pointer, and starts no second thread in a program.
        has_thread_local: false,
        singlethread: true,
        ..Default::default()
    }
}
