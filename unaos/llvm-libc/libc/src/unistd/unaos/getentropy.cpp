//===-- UnaOS implementation of getentropy --------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/unistd/getentropy.h"
#include "hdr/errno_macros.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/getrandom.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, getentropy, (void *buffer, size_t length)) {
  // check the length limit
  if (length > 256) {
    libc_errno = EIO;
    return -1;
  }

  char *cursor = static_cast<char *>(buffer);
  while (length != 0) {
    auto result = unaos_syscalls::getrandom(cursor, length, 0);
    if (!result || result.value() == 0) {
      libc_errno = !result && result.error() == ENOSYS ? ENOSYS : EIO;
      return -1;
    }
    length -= static_cast<size_t>(result.value());
    cursor += result.value();
  }
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
