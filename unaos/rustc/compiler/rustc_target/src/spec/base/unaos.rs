use crate::spec::{
    Cc, LinkerFlavor, Lld, Os, RelocModel, RelroLevel, StackProbeType, TargetOptions,
};

pub(crate) fn opts() -> TargetOptions {
    TargetOptions {
        os: Os::UnaOs,
        exe_suffix: ".ELF".into(),
        linker: Some("rust-lld".into()),
        linker_flavor: LinkerFlavor::Gnu(Cc::No, Lld::Yes),
        // A program is one static file that the kernel puts at an address of its choice and relocates.
        // What it may load are self-contained objects, such as proc macros.
        relocation_model: RelocModel::Pic,
        position_independent_executables: true,
        static_position_independent_executables: true,
        relro_level: RelroLevel::Full,
        crt_static_default: true,
        crt_static_respected: true,
        crt_static_allows_dylibs: true,
        dynamic_linking: true,
        stack_probes: StackProbeType::Inline,
        has_thread_local: true,
        ..Default::default()
    }
}
