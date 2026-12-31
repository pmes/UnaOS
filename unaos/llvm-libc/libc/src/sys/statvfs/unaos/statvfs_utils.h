//===-- Convert unaos_volume_stat to struct statvfs -------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC_SYS_STATVFS_UNAOS_STATVFS_UTILS_H
#define LLVM_LIBC_SRC_SYS_STATVFS_UNAOS_STATVFS_UTILS_H

#include "src/__support/common.h"
#include "src/__support/macros/config.h"

#include <sys/statvfs.h>
#include <sys/syscall.h> // For unaos_volume_stat.

namespace LIBC_NAMESPACE_DECL {

LIBC_INLINE void from_unaos_volume_stat(const unaos_volume_stat &from,
                                        struct statvfs *to) {
  // A volume that names no block is counted in bytes.
  const unsigned long block = from.block == 0 ? 1 : from.block;
  *to = {};
  to->f_bsize = block;
  to->f_frsize = block;
  to->f_blocks = static_cast<fsblkcnt_t>(from.total / block);
  to->f_bfree = static_cast<fsblkcnt_t>(from.free / block);
  to->f_bavail = static_cast<fsblkcnt_t>(from.available / block);
  // Left 0 where the volume does not say.
  if (from.flags & UNAOS_VOLUME_HAS_FILES) {
    to->f_files = static_cast<fsfilcnt_t>(from.files_total);
    to->f_ffree = static_cast<fsfilcnt_t>(from.files_free);
    to->f_favail = to->f_ffree;
  }
  to->f_fsid = static_cast<unsigned long>(from.volume);
  // No program gets another user's rights from its file.
  to->f_flag = ST_NOSUID;
  if (from.flags & UNAOS_VOLUME_READ_ONLY)
    to->f_flag |= ST_RDONLY;
  to->f_namemax = from.name_max;
}

} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC_SYS_STATVFS_UNAOS_STATVFS_UTILS_H
