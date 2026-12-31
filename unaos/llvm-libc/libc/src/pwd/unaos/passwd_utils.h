//===-- What the kernel tells of the user -----------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC_PWD_UNAOS_PASSWD_UTILS_H
#define LLVM_LIBC_SRC_PWD_UNAOS_PASSWD_UTILS_H

#include "hdr/errno_macros.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/whoami.h"
#include "src/__support/common.h"
#include "src/__support/macros/config.h"
#include "src/string/memory_utils/inline_memcpy.h"

#include <pwd.h>
#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {

// The kernel tells a program about its own user and no other. |is_wanted| says
// whether that is the one. The answer is an error number, and |*result| is null
// if there is no such user, as getpwuid_r has it.
template <typename Filter>
LIBC_INLINE int read_passwd(Filter is_wanted, struct passwd *pwd, char *buffer,
                            size_t size, struct passwd **result) {
  *result = nullptr;
  unaos_syscalls::WhoAmI who;
  auto record = who.read();
  if (!record)
    // Without a login there is no user.
    return record.error() == ENOENT ? 0 : record.error();
  const unaos_whoami &user = *record.value();

  // The name, the home and an empty string, each with its null character.
  if (size < static_cast<size_t>(user.name_len) + user.home_len + 3)
    return ERANGE;
  const char *const strings = who.strings();
  inline_memcpy(buffer, strings, user.name_len);
  buffer[user.name_len] = '\0';
  char *const home = buffer + user.name_len + 1;
  inline_memcpy(home, strings + user.name_len, user.home_len);
  home[user.home_len] = '\0';
  char *const empty = home + user.home_len + 1;
  *empty = '\0';

  if (!is_wanted(user.uid, buffer))
    return 0;
  pwd->pw_name = buffer;
  pwd->pw_passwd = empty;
  pwd->pw_uid = user.uid;
  pwd->pw_gid = user.gid;
  pwd->pw_gecos = empty;
  pwd->pw_dir = home;
  // The kernel does not say which shell the user has.
  pwd->pw_shell = empty;
  *result = pwd;
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC_PWD_UNAOS_PASSWD_UTILS_H
