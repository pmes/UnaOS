//===-- UnaOS implementation of getpwuid_r --------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/pwd/getpwuid_r.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"
#include "src/pwd/unaos/passwd_utils.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, getpwuid_r,
                   (uid_t uid, struct passwd *pwd, char *buffer, size_t size,
                    struct passwd **result)) {
  return read_passwd([uid](uid_t found, const char *) { return found == uid; },
                     pwd, buffer, size, result);
}

} // namespace LIBC_NAMESPACE_DECL
