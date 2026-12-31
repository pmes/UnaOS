//===-- Syscall wrapper for SYS_MAP and SYS_MAP_FILE ------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_MMAP_H
#define LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_MMAP_H

#include "hdr/sys_mman_macros.h"
#include "hdr/types/off_t.h"
#include "hdr/types/size_t.h"
#include "src/__support/OSUtil/unaos/syscall.h" // syscall_checked
#include "src/__support/common.h"
#include "src/__support/error_or.h"
#include "src/__support/macros/config.h"
#include <sys/syscall.h> // For syscall numbers

namespace LIBC_NAMESPACE_DECL {
namespace unaos_syscalls {

// New memory, zeroed, wherever the kernel has room for it.
LIBC_INLINE ErrorOr<void *> map(size_t size, int prot) {
  static_assert(PROT_NONE == UNAOS_PROT_NONE && PROT_READ == UNAOS_PROT_READ &&
                PROT_WRITE == UNAOS_PROT_WRITE);
  return syscall_checked<void *>(SYS_MAP, 0, size, prot);
}

// The contents of a file. What the program writes there stays its own.
LIBC_INLINE ErrorOr<void *> map_file(int fd, off_t offset, size_t size,
                                     int prot) {
  return syscall_checked<void *>(SYS_MAP_FILE, fd, offset, size, prot);
}

} // namespace unaos_syscalls
} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_MMAP_H
