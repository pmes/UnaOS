//===-- UnaOS syscall functions for aarch64 ---------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_AARCH64_SYSCALL_H
#define LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_AARCH64_SYSCALL_H

#include "src/__support/common.h"
#include "src/__support/macros/config.h"

// The kernel keeps every register but x0, which has the result.
#define REGISTER_DECL_0                                                        \
  register long x8 __asm__("x8") = __number;                                   \
  register long x0 __asm__("x0")
#define REGISTER_DECL_1                                                        \
  register long x8 __asm__("x8") = __number;                                   \
  register long x0 __asm__("x0") = __arg1
#define REGISTER_DECL_2                                                        \
  REGISTER_DECL_1;                                                             \
  register long x1 __asm__("x1") = __arg2
#define REGISTER_DECL_3                                                        \
  REGISTER_DECL_2;                                                             \
  register long x2 __asm__("x2") = __arg3
#define REGISTER_DECL_4                                                        \
  REGISTER_DECL_3;                                                             \
  register long x3 __asm__("x3") = __arg4

namespace LIBC_NAMESPACE_DECL {

[[gnu::always_inline]] LIBC_INLINE long syscall_impl(long __number) {
  REGISTER_DECL_0;
  LIBC_INLINE_ASM("svc #0" : "=r"(x0) : "r"(x8) : "memory", "cc");
  return x0;
}

[[gnu::always_inline]] LIBC_INLINE long syscall_impl(long __number,
                                                     long __arg1) {
  REGISTER_DECL_1;
  LIBC_INLINE_ASM("svc #0" : "+r"(x0) : "r"(x8) : "memory", "cc");
  return x0;
}

[[gnu::always_inline]] LIBC_INLINE long syscall_impl(long __number, long __arg1,
                                                     long __arg2) {
  REGISTER_DECL_2;
  LIBC_INLINE_ASM("svc #0" : "+r"(x0) : "r"(x8), "r"(x1) : "memory", "cc");
  return x0;
}

[[gnu::always_inline]] LIBC_INLINE long syscall_impl(long __number, long __arg1,
                                                     long __arg2, long __arg3) {
  REGISTER_DECL_3;
  LIBC_INLINE_ASM("svc #0"
                  : "+r"(x0)
                  : "r"(x8), "r"(x1), "r"(x2)
                  : "memory", "cc");
  return x0;
}

[[gnu::always_inline]] LIBC_INLINE long syscall_impl(long __number, long __arg1,
                                                     long __arg2, long __arg3,
                                                     long __arg4) {
  REGISTER_DECL_4;
  LIBC_INLINE_ASM("svc #0"
                  : "+r"(x0)
                  : "r"(x8), "r"(x1), "r"(x2), "r"(x3)
                  : "memory", "cc");
  return x0;
}

#undef REGISTER_DECL_0
#undef REGISTER_DECL_1
#undef REGISTER_DECL_2
#undef REGISTER_DECL_3
#undef REGISTER_DECL_4

} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_AARCH64_SYSCALL_H
