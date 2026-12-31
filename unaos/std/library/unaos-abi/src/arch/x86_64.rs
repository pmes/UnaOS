/// The kernel zeroes rdi, rsi, rdx, r8, r9 and r10 on every return and `syscall` itself takes rcx
/// and r11, so all of them are declared lost.
///
/// # Safety
/// The arguments are what call `number` wants.
#[inline]
pub unsafe fn call(number: u64, a: [u64; 4]) -> i64 {
    let r: i64;
    // SAFETY: the caller answers for the arguments; the clobbers are the kernel's whole contract.
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") number => r,
            inlateout("rdi") a[0] => _,
            inlateout("rsi") a[1] => _,
            inlateout("rdx") a[2] => _,
            inlateout("r10") a[3] => _,
            lateout("rcx") _, lateout("r11") _, lateout("r8") _, lateout("r9") _,
            options(nostack),
        )
    };
    r
}
