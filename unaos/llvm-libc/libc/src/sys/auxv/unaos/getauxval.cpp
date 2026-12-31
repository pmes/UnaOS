//===-- UnaOS implementation of getauxval ---------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/sys/auxv/getauxval.h"
#include "hdr/errno_macros.h"
#include "include/llvm-libc-macros/sys-auxv-macros.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"
#include "src/__support/macros/properties/architectures.h"

#include <sys/syscall.h> // For syscall numbers.
#include <unaos/param.h> // For EXEC_PAGESIZE.

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(unsigned long, getauxval, (unsigned long id)) {
  // The kernel passes no such vector. These are the values which it has.
  switch (id) {
  case AT_PAGESZ:
    return EXEC_PAGESIZE;
#ifdef LIBC_TARGET_ARCH_IS_AARCH64
  case AT_HWCAP:
  case AT_HWCAP2: {
    // 0 from a kernel which cannot say: nothing beyond the base architecture.
    auto result = unaos_syscalls::syscall_checked<unsigned long>(
        SYS_QUERY_NUM, id == AT_HWCAP ? UNAOS_NUM_HWCAP : UNAOS_NUM_HWCAP2);
    return result ? result.value() : 0;
  }
#endif
  default:
    libc_errno = ENOENT;
    return 0;
  }
}

} // namespace LIBC_NAMESPACE_DECL
