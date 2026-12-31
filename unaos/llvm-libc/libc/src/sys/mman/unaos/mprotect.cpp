//===-- UnaOS implementation of mprotect ----------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/sys/mman/mprotect.h"
#include "hdr/errno_macros.h"
#include "hdr/stdint_proxy.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/mprotect.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

#include <unaos/param.h> // For EXEC_PAGESIZE.

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, mprotect, (void *addr, size_t size, int prot)) {
  if (size > SIZE_MAX - EXEC_PAGESIZE) {
    libc_errno = EINVAL;
    return -1;
  }
  size = (size + EXEC_PAGESIZE - 1) & -EXEC_PAGESIZE;
  auto result = unaos_syscalls::mprotect(addr, size, prot);
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
