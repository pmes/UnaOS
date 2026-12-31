//===-- UnaOS implementation of sleep -------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/unistd/sleep.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/sleep.h"
#include "src/__support/common.h"
#include "src/__support/macros/config.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(unsigned int, sleep, (unsigned int seconds)) {
  // Nothing interrupts a sleep. Without a clock it did not sleep.
  auto result = unaos_syscalls::sleep({static_cast<time_t>(seconds), 0});
  return result ? 0 : seconds;
}

} // namespace LIBC_NAMESPACE_DECL
