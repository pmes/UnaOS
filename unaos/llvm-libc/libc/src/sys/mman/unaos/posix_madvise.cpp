//===-- UnaOS implementation of posix_madvise -----------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/sys/mman/posix_madvise.h"
#include "hdr/errno_macros.h"
#include "hdr/sys_mman_macros.h"
#include "src/__support/common.h"
#include "src/__support/macros/config.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, posix_madvise, (void *, size_t, int advice)) {
  // The kernel takes no advice, and none has to be taken.
  switch (advice) {
  case POSIX_MADV_NORMAL:
  case POSIX_MADV_SEQUENTIAL:
  case POSIX_MADV_RANDOM:
  case POSIX_MADV_WILLNEED:
  case POSIX_MADV_DONTNEED:
    return 0;
  default:
    return EINVAL;
  }
}

} // namespace LIBC_NAMESPACE_DECL
