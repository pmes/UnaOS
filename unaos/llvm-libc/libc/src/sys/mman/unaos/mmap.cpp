//===-- UnaOS implementation of mmap --------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/sys/mman/mmap.h"
#include "hdr/errno_macros.h"
#include "hdr/stdint_proxy.h"
#include "hdr/sys_mman_macros.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/mmap.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

#include <unaos/param.h> // For EXEC_PAGESIZE.

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(void *, mmap,
                   (void *, size_t size, int prot, int flags, int fd,
                    off_t offset)) {
  // The kernel chooses the address, and what a program writes to the memory of
  // a file does not go back to the file.
  if ((flags & MAP_FIXED) ||
      (!(flags & MAP_ANONYMOUS) && !(flags & MAP_PRIVATE))) {
    libc_errno = ENOTSUP;
    return MAP_FAILED;
  }
  if (size == 0 || size > SIZE_MAX - EXEC_PAGESIZE) {
    libc_errno = size == 0 ? EINVAL : ENOMEM;
    return MAP_FAILED;
  }
  size = (size + EXEC_PAGESIZE - 1) & -EXEC_PAGESIZE;

  auto result = (flags & MAP_ANONYMOUS)
                    ? unaos_syscalls::map(size, prot)
                    : unaos_syscalls::map_file(fd, offset, size, prot);
  if (!result) {
    libc_errno = result.error();
    return MAP_FAILED;
  }
  return result.value();
}

} // namespace LIBC_NAMESPACE_DECL
