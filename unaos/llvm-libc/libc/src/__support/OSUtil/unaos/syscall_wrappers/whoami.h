//===-- The user that the program runs as -----------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_WHOAMI_H
#define LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_WHOAMI_H

#include "hdr/types/size_t.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/common.h"
#include "src/__support/error_or.h"
#include "src/__support/macros/config.h"
#include <sys/syscall.h> // For syscall numbers

namespace LIBC_NAMESPACE_DECL {
namespace unaos_syscalls {

// The kernel wants room for the whole record, also for its first numbers only.
class WhoAmI {
  alignas(unaos_whoami) char record[UNAOS_WHOAMI_MAX];

public:
  // ENOENT: without a login there is no user. The strings behind the struct are
  // as long as it says.
  LIBC_INLINE ErrorOr<const unaos_whoami *> read() {
    auto length = syscall_checked<size_t>(SYS_WHOAMI, record, sizeof(record));
    if (!length)
      return Error(length.error());
    return reinterpret_cast<const unaos_whoami *>(record);
  }
  LIBC_INLINE const char *strings() const {
    return record + sizeof(unaos_whoami);
  }
};

} // namespace unaos_syscalls
} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_WHOAMI_H
