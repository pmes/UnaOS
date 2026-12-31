//===-- UnaOS implementation of getpwnam_r --------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/pwd/getpwnam_r.h"
#include "src/__support/CPP/string_view.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"
#include "src/pwd/unaos/passwd_utils.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, getpwnam_r,
                   (const char *name, struct passwd *pwd, char *buffer,
                    size_t size, struct passwd **result)) {
  return read_passwd(
      [name](uid_t, const char *found) {
        return cpp::string_view(found) == name;
      },
      pwd, buffer, size, result);
}

} // namespace LIBC_NAMESPACE_DECL
