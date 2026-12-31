//===-- Paths as the kernel takes them --------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_FULL_PATH_H
#define LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_FULL_PATH_H

#include "hdr/limits_macros.h"
#include "hdr/types/size_t.h"
#include "src/__support/CPP/string_view.h"
#include "src/__support/error_or.h"
#include "src/__support/macros/config.h"

namespace LIBC_NAMESPACE_DECL {
namespace unaos_syscalls {

// The kernel takes absolute paths with no empty, "." or ".." component. There
// are no symbolic links, so the text of a path decides what it names.
class FullPath {
  char buffer[PATH_MAX];
  size_t length = 0;

  // Put |path| behind what is there. With |in_folder| the start is a folder and
  // not the root, so ".." must not go above it.
  ErrorOr<int> append(cpp::string_view path, bool in_folder = false);

public:
  // Make |path| absolute. The answer is in this object, with a null character
  // after it. A path written as a folder, as "a/" or "a/.", fails if something
  // else is there.
  ErrorOr<cpp::string_view> resolve(cpp::string_view path);

  // The same for a path that starts at the folder |dfd|, unless it is absolute
  // or |dfd| is AT_FDCWD. If is_full(answer), it is for the kernel's calls that
  // take a path. Otherwise it is for those that take a folder and a name, and
  // empty for the folder itself. The folder may be moved at any time, so its
  // path is not used: ".." above it fails with ENOTSUP.
  ErrorOr<cpp::string_view> resolve_at(int dfd, cpp::string_view path);
};

// Whether what resolve_at gave is a path from the root.
LIBC_INLINE bool is_full(cpp::string_view path) {
  return path.starts_with('/');
}

// Whether |path| can only name a folder.
bool is_written_as_folder(cpp::string_view path);

} // namespace unaos_syscalls
} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_FULL_PATH_H
