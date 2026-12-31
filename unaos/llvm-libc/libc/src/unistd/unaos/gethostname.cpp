//===-- UnaOS implementation of gethostname -------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/unistd/gethostname.h"
#include "hdr/errno_macros.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"
#include "src/string/memory_utils/inline_memcpy.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, gethostname, (char *name, size_t size)) {
  // The kernel has no name for the machine.
  constexpr char HOST_NAME[] = "unaos";
  if (size < sizeof(HOST_NAME)) {
    libc_errno = ENAMETOOLONG;
    return -1;
  }
  inline_memcpy(name, HOST_NAME, sizeof(HOST_NAME));
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
