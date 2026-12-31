//===-- UnaOS implementation of fcntl -------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/fcntl/fcntl.h"
#include "hdr/errno_macros.h"
#include "hdr/fcntl_macros.h"
#include "hdr/stdint_proxy.h"
#include "hdr/stdio_macros.h" // For SEEK_SET.
#include "hdr/types/struct_flock.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/close.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/dup.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/file_lock.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/stat.h"
#include "src/__support/common.h"
#include "src/__support/error_or.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

#include <stdarg.h>
#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {

// Return a copy of |fd| which is not less than |min|. The kernel gives the
// lowest free number, so take numbers until one is high enough.
static ErrorOr<int> dup_from(int fd, int min) {
  if (min < 0)
    return Error(EINVAL);
  ErrorOr<int> copy = unaos_syscalls::dup(fd);
  if (!copy || copy.value() >= min)
    return copy;
  ErrorOr<int> result = dup_from(fd, min);
  unaos_syscalls::close(copy.value());
  return result;
}

// The kernel locks a file as a whole, and what holds the lock is the open file:
// that is F_OFD_SETLK. F_SETLK is the same here, so a program can shut itself
// out by opening the file twice, where POSIX lets it in. A lock on a part of
// the file is not made into one on all of it.
static ErrorOr<int> set_lock(int fd, const struct flock &lock, bool wait) {
  int operation;
  switch (lock.l_type) {
  case F_RDLCK:
    operation = wait ? UNAOS_LOCK_SHARED : UNAOS_LOCK_TRY_SHARED;
    break;
  case F_WRLCK:
    operation = wait ? UNAOS_LOCK_EXCLUSIVE : UNAOS_LOCK_TRY_EXCLUSIVE;
    break;
  case F_UNLCK:
    operation = UNAOS_LOCK_UNLOCK;
    break;
  default:
    return Error(EINVAL);
  }
  if (lock.l_whence != SEEK_SET || lock.l_start != 0 || lock.l_len != 0)
    return Error(ENOTSUP);
  return unaos_syscalls::lock_file(fd, operation);
}

LLVM_LIBC_FUNCTION(int, fcntl, (int fd, int cmd, ...)) {
  va_list varargs;
  va_start(varargs, cmd);
  // An int or a pointer, by |cmd|. Both are passed alike.
  void *const pointer = va_arg(varargs, void *);
  va_end(varargs);
  const int arg = static_cast<int>(reinterpret_cast<uintptr_t>(pointer));

  switch (cmd) {
  case F_DUPFD:
  case F_DUPFD_CLOEXEC: {
    auto result = dup_from(fd, arg);
    if (!result) {
      libc_errno = result.error();
      return -1;
    }
    return result.value();
  }
  case F_GETFD:
  case F_SETFD: {
    unaos_stat buf;
    auto result = unaos_syscalls::fstat(fd, &buf);
    if (!result) {
      libc_errno = result.error();
      return -1;
    }
    // A started program gets only its standard streams, so FD_CLOEXEC is always
    // set, and cannot be cleared.
    if (cmd == F_GETFD)
      return FD_CLOEXEC;
    if (arg & FD_CLOEXEC)
      return 0;
    libc_errno = ENOTSUP;
    return -1;
  }
  case F_SETLK:
  case F_SETLKW:
  case F_OFD_SETLK:
  case F_OFD_SETLKW: {
    auto result = set_lock(fd, *static_cast<const struct flock *>(pointer),
                           cmd == F_SETLKW || cmd == F_OFD_SETLKW);
    if (!result) {
      libc_errno = result.error();
      return -1;
    }
    return 0;
  }
  case F_GETLK:
  case F_OFD_GETLK:
    // The kernel does not tell who has a lock.
    libc_errno = ENOTSUP;
    return -1;
  case F_GETFL:
  case F_SETFL: {
    // The kernel does not tell how a file was opened, so O_NONBLOCK is all that
    // F_GETFL can say: no access mode, no O_APPEND.
    if (cmd == F_SETFL && (arg & O_APPEND)) {
      libc_errno = ENOTSUP;
      return -1;
    }
    auto result = unaos_syscalls::syscall_checked<int>(
        SYS_FILE_FLAGS, fd, cmd == F_SETFL ? UNAOS_FLAG_NOWAIT : 0,
        cmd == F_SETFL && (arg & O_NONBLOCK) ? UNAOS_FLAG_NOWAIT : 0);
    if (!result) {
      libc_errno = result.error();
      return -1;
    }
    if (cmd == F_SETFL)
      return 0;
    return (result.value() & UNAOS_FLAG_NOWAIT) ? O_NONBLOCK : 0;
  }
  default:
    libc_errno = EINVAL;
    return -1;
  }
}

} // namespace LIBC_NAMESPACE_DECL
