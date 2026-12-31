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
        // The kernel's loader applies no relocations, so a program is linked for the one address where
        // it runs. That is above 4 GiB, out of reach for the 32-bit addresses of the static model.
        relocation_model: RelocModel::Pie,
        stack_probes: StackProbeType::Inline,
        has_thread_local: true,
        ..Default::default()
    }
}
