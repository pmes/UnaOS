//===-- UnaOS implementation of realpath ----------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/stdlib/realpath.h"
#include "hdr/errno_macros.h"
#include "src/__support/CPP/optional.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/full_path.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/stat.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"
#include "src/string/allocating_string_utils.h"
#include "src/string/memory_utils/inline_memcpy.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(char *, realpath,
                   (const char *__restrict path,
                    char *__restrict resolved_path)) {
  if (path == nullptr) {
    libc_errno = EINVAL;
    return nullptr;
  }

  unaos_syscalls::FullPath full_path;
  auto view = full_path.resolve(path);
  if (!view) {
    libc_errno = view.error();
    return nullptr;
  }
  // All of it has to exist.
  unaos_stat buf;
  auto result = unaos_syscalls::stat(view.value(), &buf);
  if (!result) {
    libc_errno = result.error();
    return nullptr;
  }

  if (resolved_path == nullptr) {
    cpp::optional<char *> copy = internal::strdup(view.value().data());
    if (!copy) {
      libc_errno = ENOMEM;
      return nullptr;
    }
    return *copy;
  }
  inline_memcpy(resolved_path, view.value().data(), view.value().size() + 1);
  return resolved_path;
}

} // namespace LIBC_NAMESPACE_DECL
