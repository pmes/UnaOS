//===-- UnaOS implementation of statvfs -----------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/sys/statvfs/statvfs.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/volume_stat.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"
#include "src/sys/statvfs/unaos/statvfs_utils.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, statvfs,
                   (const char *__restrict path,
                    struct statvfs *__restrict buf)) {
  unaos_volume_stat volume;
  auto result = unaos_syscalls::volume_stat(path, &volume);
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  from_unaos_volume_stat(volume, buf);
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
