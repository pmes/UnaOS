//===-- UnaOS implementation of sysconf -----------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/unistd/sysconf.h"
#include "hdr/errno_macros.h"
#include "hdr/unistd_macros.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

#include <sys/syscall.h> // For syscall numbers.
#include <unaos/param.h> // For EXEC_PAGESIZE.

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(long, sysconf, (int name)) {
  switch (name) {
  case _SC_ARG_MAX:
    return UNAOS_SPAWN_WORDS_MAX;
  case _SC_GETPW_R_SIZE_MAX:
    return UNAOS_WHOAMI_MAX;
  case _SC_PAGESIZE:
    return EXEC_PAGESIZE;
  case _SC_NPROCESSORS_CONF:
  case _SC_NPROCESSORS_ONLN: {
    auto result =
        unaos_syscalls::syscall_checked<long>(SYS_QUERY_NUM, UNAOS_NUM_CPUS);
    if (!result) {
      libc_errno = result.error();
      return -1;
    }
    return result.value();
  }
  case _SC_THREADS:
    return _POSIX_THREADS;
  default:
    libc_errno = EINVAL;
    return -1;
  }
}

} // namespace LIBC_NAMESPACE_DECL
