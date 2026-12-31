//===-- Conversion between the UnaOS and the POSIX stat ---------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC_SYS_STAT_UNAOS_STAT_UTILS_H
#define LLVM_LIBC_SRC_SYS_STAT_UNAOS_STAT_UTILS_H

#include "hdr/errno_macros.h"
#include "hdr/sys_stat_macros.h"
#include "hdr/types/struct_stat.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/whoami.h"
#include "src/__support/common.h"
#include "src/__support/macros/config.h"

#include <sys/syscall.h> // For unaos_stat.

namespace LIBC_NAMESPACE_DECL {

// Files have no permission bits. What the program may do with a file shows when
// it does it.
LIBC_INLINE_VAR constexpr mode_t EVERYTHING = S_IRWXU | S_IRWXG | S_IRWXO;

// What chmod and its kind answer for a file that exists: 0 if it has |mode|
// already, as when the mode of one file is given to another.
LIBC_INLINE int change_mode(mode_t mode) {
  constexpr mode_t ALL_BITS = EVERYTHING | S_ISUID | S_ISGID | S_ISVTX;
  return (mode & ALL_BITS) == EVERYTHING ? 0 : ENOSYS;
}

// The owner of a file that is not the caller's, or of which the kernel does not
// know whose it is. It does not tell more.
LIBC_INLINE_VAR constexpr unsigned NOT_THE_CALLER = static_cast<unsigned>(-2);

LIBC_INLINE void set_owner(const unaos_stat &from, struct stat *to) {
  to->st_uid = NOT_THE_CALLER;
  to->st_gid = NOT_THE_CALLER;
  constexpr unsigned OWNED = UNAOS_STAT_HAS_OWNER | UNAOS_STAT_OWNED;
  if ((from.flags & OWNED) != OWNED)
    return;
  unaos_syscalls::WhoAmI user;
  if (auto result = user.read()) {
    to->st_uid = result.value()->uid;
    to->st_gid = result.value()->gid;
  }
}

LIBC_INLINE void from_unaos_stat(const unaos_stat &from, struct stat *to) {
  *to = {};
  switch (from.kind) {
  case UNAOS_KIND_FOLDER:
    to->st_mode = S_IFDIR | EVERYTHING;
    break;
  case UNAOS_KIND_PIPE:
    to->st_mode = S_IFIFO | EVERYTHING;
    break;
  case UNAOS_KIND_CONSOLE:
  case UNAOS_KIND_NULL:
    to->st_mode = S_IFCHR | EVERYTHING;
    break;
  default:
    to->st_mode = S_IFREG | EVERYTHING;
    break;
  }
  to->st_dev = static_cast<dev_t>(from.volume);
  to->st_ino = static_cast<ino_t>(from.id);
  to->st_nlink = 1;
  to->st_size = static_cast<off_t>(from.size);
  to->st_blksize = 4096;
  to->st_blocks = static_cast<blkcnt_t>((from.size + 511) / 512);
  // A time which the volume does not keep is 0.
  to->st_atim.tv_sec = static_cast<time_t>(from.accessed);
  to->st_atim.tv_nsec = from.accessed_ns;
  to->st_mtim.tv_sec = static_cast<time_t>(from.modified);
  to->st_mtim.tv_nsec = from.modified_ns;
  set_owner(from, to);
  // The kernel does not tell when the other data of a file were changed.
  to->st_ctim = to->st_mtim;
}

} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC_SYS_STAT_UNAOS_STAT_UTILS_H
