//===-- What pathconf and fpathconf share -----------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC_UNISTD_UNAOS_PATHCONF_UTILS_H
#define LLVM_LIBC_SRC_UNISTD_UNAOS_PATHCONF_UTILS_H

#include "hdr/errno_macros.h"
#include "hdr/limits_macros.h"
#include "hdr/unistd_macros.h"
#include "src/__support/common.h"
#include "src/__support/error_or.h"
#include "src/__support/macros/config.h"

#include <sys/syscall.h> // For UNAOS_PATH_MAX.

namespace LIBC_NAMESPACE_DECL {

// The kernel has one set of limits, for every volume and every path.
LIBC_INLINE ErrorOr<long> pathconfig(int name) {
  switch (name) {
  case _PC_NAME_MAX:
    return NAME_MAX;
  case _PC_PATH_MAX:
    // The null character counts here and not in the kernel.
    static_assert(PATH_MAX == UNAOS_PATH_MAX);
    return PATH_MAX;
  case _PC_NO_TRUNC:
    return _POSIX_NO_TRUNC;
  case _PC_LINK_MAX:
    return 1;
  case _PC_2_SYMLINKS:
    return 0;
  default:
    return Error(EINVAL);
  }
}

} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC_UNISTD_UNAOS_PATHCONF_UTILS_H
