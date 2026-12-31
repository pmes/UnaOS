//===-- Helpers for the UnaOS wait functions --------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC_SYS_WAIT_UNAOS_WAIT_UTILS_H
#define LLVM_LIBC_SRC_SYS_WAIT_UNAOS_WAIT_UTILS_H

#include "hdr/errno_macros.h"
#include "hdr/signal_macros.h"
#include "hdr/types/pid_t.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/common.h"
#include "src/__support/error_or.h"
#include "src/__support/macros/config.h"

#include <sys/syscall.h> // For syscall numbers.
#include <sys/wait.h>    // For WNOHANG and W_EXITCODE.

namespace LIBC_NAMESPACE_DECL {
namespace internal {

LIBC_INLINE ErrorOr<pid_t> wait_pid(pid_t pid, int *wait_status, int options) {
  if (options & ~(WNOHANG | WUNTRACED))
    return Error(EINVAL);
  // The kernel waits for one child, which has to be named.
  if (pid <= 0)
    return Error(ENOSYS);

  unaos_wait_status status;
  auto result = unaos_syscalls::syscall_checked<int>(
      SYS_WAIT_PID, pid, &status, (options & WNOHANG) ? UNAOS_WAIT_NOHANG : 0);
  if (!result) {
    if ((options & WNOHANG) && result.error() == EAGAIN)
      return 0;
    return Error(result.error());
  }

  if (wait_status != nullptr) {
    switch (status.kind) {
    case UNAOS_WAIT_EXITED:
      *wait_status = W_EXITCODE(static_cast<int>(status.code & 0xff), 0);
      break;
    case UNAOS_WAIT_KILLED:
      *wait_status = W_EXITCODE(0, SIGKILL);
      break;
    default:
      // The processor refused to go on. The kernel does not tell why.
      *wait_status = W_EXITCODE(0, SIGSEGV);
      break;
    }
  }
  return pid;
}

} // namespace internal
} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC_SYS_WAIT_UNAOS_WAIT_UTILS_H
