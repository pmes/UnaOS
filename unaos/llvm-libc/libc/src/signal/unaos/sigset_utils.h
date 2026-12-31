//===-- Helpers for sigset_t on UnaOS ---------------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC_SIGNAL_UNAOS_SIGSET_UTILS_H
#define LLVM_LIBC_SRC_SIGNAL_UNAOS_SIGSET_UTILS_H

#include "hdr/signal_macros.h"
#include "hdr/types/sigset_t.h"
#include "hdr/types/size_t.h"
#include "src/__support/common.h"
#include "src/__support/macros/config.h"

namespace LIBC_NAMESPACE_DECL {
namespace internal {

LIBC_INLINE constexpr size_t BITS_PER_SIGWORD = sizeof(unsigned long) * 8;

LIBC_INLINE constexpr bool is_signal(int signum) {
  return signum > 0 && signum <= NSIG;
}

LIBC_INLINE unsigned long &sigset_word(sigset_t &set, int signum) {
  return set.__signals[(signum - 1) / BITS_PER_SIGWORD];
}

LIBC_INLINE constexpr unsigned long sigset_bit(int signum) {
  return 1ul << ((signum - 1) % BITS_PER_SIGWORD);
}

} // namespace internal
} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC_SIGNAL_UNAOS_SIGSET_UTILS_H
