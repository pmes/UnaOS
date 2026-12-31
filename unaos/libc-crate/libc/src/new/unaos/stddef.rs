//! Header: `stddef.h`

cfg_if! {
    if #[cfg(target_arch = "aarch64")] {
        pub type wchar_t = u32;
    } else {
        pub type wchar_t = i32;
    }
}
