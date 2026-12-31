//===-- Implementation of unaos_handle_from_fd ----------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/unistd/unaos/unaos_handle_from_fd.h"
#include "hdr/errno_macros.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

#include <sys/syscall.h> // For UNAOS_HANDLE_NULL.

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(unsigned long long, unaos_handle_from_fd, (int fd)) {
  if (fd < 0) {
    libc_errno = EBADF;
    return UNAOS_HANDLE_NULL;
  }
  return static_cast<unsigned long long>(fd);
}

} // namespace LIBC_NAMESPACE_DECL
