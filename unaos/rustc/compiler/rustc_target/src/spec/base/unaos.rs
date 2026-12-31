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
        // A program is one static file at a fixed address above 4 GiB, out of reach for the 32-bit
        // addresses of the static model. What it may load are self-contained objects, such as proc
        // macros, and those need `Pic`.
        relocation_model: RelocModel::Pic,
        crt_static_default: true,
        crt_static_respected: true,
        crt_static_allows_dylibs: true,
        dynamic_linking: true,
        stack_probes: StackProbeType::Inline,
        has_thread_local: true,
        ..Default::default()
    }
}
