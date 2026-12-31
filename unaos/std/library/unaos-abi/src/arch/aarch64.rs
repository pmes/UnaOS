/// The kernel gives every register back as it was, the vector registers too, but x0, which has the
/// answer.
///
/// # Safety
/// The arguments are what call `number` wants.
#[inline]
pub unsafe fn call(number: u64, a: [u64; 4]) -> i64 {
    let r: i64;
    // SAFETY: the caller answers for the arguments; x0 is all that the kernel changes.
    unsafe {
        core::arch::asm!(
            "svc #0",
            in("x8") number,
            inlateout("x0") a[0] => r,
            in("x1") a[1],
            in("x2") a[2],
            in("x3") a[3],
            options(nostack),
        )
    };
    r
}
