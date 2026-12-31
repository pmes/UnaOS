//===-- UnaOS implementation of an exit function --------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/__support/OSUtil/exit.h"
#include "src/__support/OSUtil/unaos/syscall.h" // syscall_impl
#include "src/__support/common.h"
#include "src/__support/macros/config.h"

#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {
namespace internal {

// SYS_EXIT ends every thread of the program.
[[noreturn]] void exit(int status) {
  for (;;)
    LIBC_NAMESPACE::syscall_impl<long>(SYS_EXIT, status);
}

} // namespace internal
} // namespace LIBC_NAMESPACE_DECL
