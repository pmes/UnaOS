//===-- Implementation of FullPath ----------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/__support/OSUtil/unaos/syscall_wrappers/full_path.h"
#include "hdr/errno_macros.h"
#include "hdr/fcntl_macros.h"
#include "src/__support/OSUtil/path.h"
#include "src/__support/OSUtil/unaos/syscall.h" // syscall_checked
#include "src/__support/OSUtil/unaos/syscall_wrappers/getcwd.h"
#include "src/string/memory_utils/inline_memcpy.h"

#include <sys/syscall.h> // For syscall numbers

namespace LIBC_NAMESPACE_DECL {
namespace unaos_syscalls {

// The root is the empty path here.
ErrorOr<int> FullPath::append(cpp::string_view path, bool in_folder) {
  while (!path.empty()) {
    size_t end = path.find_first_of(path::SEPARATOR);
    if (end == cpp::string_view::npos)
      end = path.size();
    cpp::string_view component = path.substr(0, end);
    path.remove_prefix(end < path.size() ? end + 1 : end);

    if (component.empty() || component == path::CURRENT_DIR_COMPONENT)
      continue;
    if (component == path::PARENT_DIR_COMPONENT) {
      if (in_folder && length == 0)
        return Error(ENOTSUP);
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
  return 0;
}

ErrorOr<cpp::string_view> FullPath::resolve(cpp::string_view path) {
  if (path.empty())
    return Error(ENOENT);

  length = 0;
  if (!path::is_absolute(path)) {
    char cwd[PATH_MAX];
    auto cwd_length = getcwd(cwd, PATH_MAX);
    if (!cwd_length)
      return Error(cwd_length.error());
    if (auto result = append(cwd); !result)
      return Error(result.error());
  }
  if (auto result = append(path); !result)
    return Error(result.error());
  if (length == 0)
    buffer[length++] = path::SEPARATOR;
  buffer[length] = '\0';

  if (is_written_as_folder(path)) {
    unaos_stat buf;
    auto result =
        syscall_checked<int>(SYS_PATH_STAT, buffer, length, &buf, sizeof(buf));
    if (result && buf.kind != UNAOS_KIND_FOLDER)
      return Error(ENOTDIR);
  }
  return cpp::string_view(buffer, length);
}

ErrorOr<cpp::string_view> FullPath::resolve_at(int dfd, cpp::string_view path) {
  if (dfd == AT_FDCWD || path::is_absolute(path))
    return resolve(path);
  if (path.empty())
    return Error(ENOENT);

  length = 0;
  if (auto result = append(path, /*in_folder=*/true); !result)
    return Error(result.error());
  buffer[length] = '\0';
  if (length == 0)
    return cpp::string_view(buffer, 0);

  // Without the separator in front.
  const cpp::string_view name(buffer + 1, length - 1);
  if (is_written_as_folder(path)) {
    unaos_stat buf;
    auto result =
        syscall_checked<int>(SYS_STAT_AT, dfd, name.data(), name.size(), &buf);
    if (result && buf.kind != UNAOS_KIND_FOLDER)
      return Error(ENOTDIR);
  }
  return name;
}

bool is_written_as_folder(cpp::string_view path) {
  const size_t separator = path.find_last_of(path::SEPARATOR);
  const cpp::string_view last =
      separator == cpp::string_view::npos ? path : path.substr(separator + 1);
  return last.empty() || last == path::CURRENT_DIR_COMPONENT ||
         last == path::PARENT_DIR_COMPONENT;
}

} // namespace unaos_syscalls
} // namespace LIBC_NAMESPACE_DECL
