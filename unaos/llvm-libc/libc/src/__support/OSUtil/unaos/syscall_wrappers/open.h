//===-- Syscall wrapper for SYS_FILE_OPEN -----------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_OPEN_H
#define LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_OPEN_H

#include "hdr/errno_macros.h"
#include "hdr/fcntl_macros.h"
#include "hdr/types/mode_t.h"
#include "src/__support/CPP/string_view.h"
#include "src/__support/OSUtil/unaos/syscall.h" // syscall_checked
#include "src/__support/OSUtil/unaos/syscall_wrappers/full_path.h"
#include "src/__support/common.h"
#include "src/__support/error_or.h"
#include "src/__support/macros/config.h"
#include <sys/syscall.h> // For syscall numbers

namespace LIBC_NAMESPACE_DECL {
namespace unaos_syscalls {

// |flags| are O_* flags. Files have no permission bits, so the
// mode has no meaning.
LIBC_INLINE ErrorOr<int> openat(int dfd, cpp::string_view path, int flags) {
  static_assert(O_RDONLY == UNAOS_OPEN_READ && O_WRONLY == UNAOS_OPEN_WRITE &&
                O_APPEND == UNAOS_OPEN_APPEND && O_CREAT == UNAOS_OPEN_CREATE &&
                O_EXCL == UNAOS_OPEN_CREATE_NEW &&
                O_TRUNC == UNAOS_OPEN_TRUNCATE);
  // The kernel has one flag for O_CREAT and O_EXCL together.
  int kernel_flags = flags & (O_ACCMODE | O_APPEND | O_CREAT | O_TRUNC);
  if ((flags & O_CREAT) && (flags & O_EXCL))
    kernel_flags = (kernel_flags & ~O_CREAT) | O_EXCL;

  // A folder is not made with this call.
  if ((flags & O_CREAT) && is_written_as_folder(path))
    return Error(EISDIR);
  FullPath full_path;
  auto view = full_path.resolve_at(dfd, path);
  if (!view)
    return Error(view.error());
  const char *name = view.value().data();
  const size_t length = view.value().size();
  // The folder itself, opened again: no name says that to the kernel.
  if (length == 0)
    return Error(ENOTSUP);
  ErrorOr<int> fd =
      is_full(view.value())
          ? syscall_checked<int>(SYS_FILE_OPEN, name, length, kernel_flags)
          : syscall_checked<int>(SYS_FILE_OPEN_AT, dfd, name, length,
                                 kernel_flags);
  if (!fd)
    return fd;

  int error = 0;
  if (flags & O_DIRECTORY) {
    unaos_stat buf;
    auto result =
        syscall_checked<int>(SYS_FILE_STAT, fd.value(), &buf, sizeof(buf));
    if (!result)
      error = result.error();
    else if (buf.kind != UNAOS_KIND_FOLDER)
      error = ENOTDIR;
  }
  if (error == 0 && (flags & O_NONBLOCK)) {
    auto result = syscall_checked<int>(SYS_FILE_FLAGS, fd.value(),
                                       UNAOS_FLAG_NOWAIT, UNAOS_FLAG_NOWAIT);
    if (!result)
      error = result.error();
  }
  if (error == 0)
    return fd;
  syscall_impl<long>(SYS_FILE_CLOSE, fd.value());
  return Error(error);
}

LIBC_INLINE ErrorOr<int> open(cpp::string_view path, int flags,
                              [[maybe_unused]] mode_t mode = 0) {
  return openat(AT_FDCWD, path, flags);
}

} // namespace unaos_syscalls
} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_OPEN_H
