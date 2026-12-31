//===-- Implementation of unaos_fd_from_handle ----------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/unistd/unaos/unaos_fd_from_handle.h"
#include "hdr/errno_macros.h"
#include "hdr/limits_macros.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, unaos_fd_from_handle, (unsigned long long handle)) {
  if (handle > static_cast<unsigned long long>(INT_MAX)) {
    libc_errno = EBADF;
    return -1;
  }
  return static_cast<int>(handle);
}

} // namespace LIBC_NAMESPACE_DECL
