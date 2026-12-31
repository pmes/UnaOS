//===-- UnaOS syscall functions for x86_64 ----------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_X86_64_SYSCALL_H
#define LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_X86_64_SYSCALL_H

#include "src/__support/common.h"
#include "src/__support/macros/config.h"

// The kernel does not keep the registers it takes arguments in: on return they
// are zero, whether the call uses them or not. The instruction itself takes rcx
// and r11.
#define SYSCALL_CLOBBER_LIST "rcx", "r11", "memory"

namespace LIBC_NAMESPACE_DECL {

[[gnu::always_inline]] LIBC_INLINE long syscall_impl(long __number) {
  LIBC_INLINE_ASM("syscall"
                  : "+a"(__number)
                  :
                  : "r10", "rdx", "rsi", "rdi", "r8", "r9",
                    SYSCALL_CLOBBER_LIST);
  return __number;
}

[[gnu::always_inline]] LIBC_INLINE long syscall_impl(long __number,
                                                     long __arg1) {
  LIBC_INLINE_ASM("syscall"
                  : "+a"(__number), "+D"(__arg1)
                  :
                  : "r10", "rdx", "rsi", "r8", "r9", SYSCALL_CLOBBER_LIST);
  return __number;
}

[[gnu::always_inline]] LIBC_INLINE long syscall_impl(long __number, long __arg1,
                                                     long __arg2) {
  LIBC_INLINE_ASM("syscall"
                  : "+a"(__number), "+D"(__arg1), "+S"(__arg2)
                  :
                  : "r10", "rdx", "r8", "r9", SYSCALL_CLOBBER_LIST);
  return __number;
}

[[gnu::always_inline]] LIBC_INLINE long syscall_impl(long __number, long __arg1,
                                                     long __arg2, long __arg3) {
  LIBC_INLINE_ASM("syscall"
                  : "+a"(__number), "+D"(__arg1), "+S"(__arg2), "+d"(__arg3)
                  :
                  : "r10", "r8", "r9", SYSCALL_CLOBBER_LIST);
  return __number;
}

[[gnu::always_inline]] LIBC_INLINE long syscall_impl(long __number, long __arg1,
                                                     long __arg2, long __arg3,
                                                     long __arg4) {
  register long r10 __asm__("r10") = __arg4;
  LIBC_INLINE_ASM("syscall"
                  : "+a"(__number), "+D"(__arg1), "+S"(__arg2), "+d"(__arg3),
                    "+r"(r10)
                  :
                  : "r8", "r9", SYSCALL_CLOBBER_LIST);
  return __number;
}

#undef SYSCALL_CLOBBER_LIST

} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_X86_64_SYSCALL_H
