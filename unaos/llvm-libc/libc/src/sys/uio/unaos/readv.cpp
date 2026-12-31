//===-- UnaOS implementation of readv -------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/sys/uio/readv.h"
#include "hdr/errno_macros.h"
#include "hdr/types/ssize_t.h"
#include "hdr/types/struct_iovec.h"
#include "src/__support/OSUtil/unaos/joined_buffer.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/read.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(ssize_t, readv,
                   (int fd, const struct iovec *iov, int iovcnt)) {
  // As many as Linux takes.
  constexpr int LONGEST_ARRAY = 1024;
  if (iovcnt <= 0 || iovcnt > LONGEST_ARRAY) {
    libc_errno = EINVAL;
    return -1;
  }
  internal::JoinedBuffer buffer;
  if (const int error = buffer.join(iov, static_cast<size_t>(iovcnt))) {
    libc_errno = error;
    return -1;
  }
  auto result = unaos_syscalls::read(fd, buffer.data, buffer.size);
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  buffer.scatter(static_cast<size_t>(result.value()));
  return result.value();
}

} // namespace LIBC_NAMESPACE_DECL
