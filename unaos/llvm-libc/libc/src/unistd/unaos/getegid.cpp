//===-- UnaOS implementation of getegid -----------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/unistd/getegid.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/common.h"
#include "src/__support/macros/config.h"

#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(gid_t, getegid, ()) {
  // The record begins with the user's number and the group's number.
  unsigned record[2];
  long length = syscall_impl<long>(SYS_WHOAMI, record, sizeof(record));
  // Without a login there is no user.
  return length < static_cast<long>(sizeof(record)) ? static_cast<gid_t>(-1)
                                                    : record[1];
}

} // namespace LIBC_NAMESPACE_DECL
