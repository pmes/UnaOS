//===-- UnaOS implementation of realpath ----------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/stdlib/realpath.h"
#include "hdr/errno_macros.h"
#include "hdr/limits_macros.h"
#include "src/__support/CPP/optional.h"
#include "src/__support/CPP/string_view.h"
#include "src/__support/OSUtil/path.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/getcwd.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/stat.h"
#include "src/__support/common.h"
#include "src/__support/error_or.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"
#include "src/string/allocating_string_utils.h"
#include "src/string/memory_utils/inline_memcpy.h"

namespace LIBC_NAMESPACE_DECL {

// Append the components of |path| to the absolute path of |length| characters
// in |buffer|, which has PATH_MAX. Return the new length. The root is the empty
// path here.
static ErrorOr<size_t> append(cpp::string_view path, char *buffer,
                              size_t length) {
  while (!path.empty()) {
    size_t end = path.find_first_of(path::SEPARATOR);
    if (end == cpp::string_view::npos)
      end = path.size();
    cpp::string_view component = path.substr(0, end);
    path.remove_prefix(end < path.size() ? end + 1 : end);

    if (component.empty() || component == path::CURRENT_DIR_COMPONENT)
      continue;
    if (component == path::PARENT_DIR_COMPONENT) {
      while (length > 0 && buffer[--length] != path::SEPARATOR)
        ;
      continue;
    }
    // One for the separator and one for the null character.
    if (length + component.size() + 2 > PATH_MAX)
      return Error(ENAMETOOLONG);
    buffer[length++] = path::SEPARATOR;
    inline_memcpy(buffer + length, component.data(), component.size());
    length += component.size();
  }
  return length;
}

// There are no symbolic links, so the text of a path decides what it names.
static ErrorOr<size_t> resolve(cpp::string_view path, char *buffer) {
  if (path.empty())
    return Error(ENOENT);

  ErrorOr<size_t> length = 0;
  if (!path::is_absolute(path)) {
    char cwd[PATH_MAX];
    auto cwd_length = unaos_syscalls::getcwd(cwd, PATH_MAX);
    if (!cwd_length)
      return Error(cwd_length.error());
    length = append(cwd, buffer, 0);
    if (!length)
      return length;
  }
  length = append(path, buffer, length.value());
  if (!length)
    return length;
  if (length.value() == 0) {
    buffer[0] = path::SEPARATOR;
    length = 1;
  }
  buffer[length.value()] = '\0';

  // All of it has to exist, and what is written as a folder has to be one.
  unaos_stat buf;
  auto result = unaos_syscalls::stat(buffer, &buf);
  if (!result)
    return Error(result.error());
  if (path.back() == path::SEPARATOR && buf.kind != UNAOS_KIND_FOLDER)
    return Error(ENOTDIR);
  return length;
}

LLVM_LIBC_FUNCTION(char *, realpath,
                   (const char *__restrict path,
                    char *__restrict resolved_path)) {
  if (path == nullptr) {
    libc_errno = EINVAL;
    return nullptr;
  }

  char buffer[PATH_MAX];
  auto length = resolve(path, buffer);
  if (!length) {
    libc_errno = length.error();
    return nullptr;
  }

  if (resolved_path == nullptr) {
    cpp::optional<char *> copy = internal::strdup(buffer);
    if (!copy) {
      libc_errno = ENOMEM;
      return nullptr;
    }
    return *copy;
  }
  inline_memcpy(resolved_path, buffer, length.value() + 1);
  return resolved_path;
}

} // namespace LIBC_NAMESPACE_DECL
