//===-- UnaOS implementation of vsyslog -----------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/syslog/vsyslog.h"
#include "hdr/types/pid_t.h"
#include "hdr/types/size_t.h"
#include "hdr/unistd_macros.h"
#include "include/llvm-libc-macros/syslog-macros.h"
#include "src/__support/CPP/mutex.h"
#include "src/__support/CPP/string_view.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/write.h"
#include "src/__support/common.h"
#include "src/__support/integer_to_string.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"
#include "src/stdio/vsnprintf.h"
#include "src/string/memory_utils/inline_memcpy.h"
#include "src/syslog/unaos/log.h"
#include "src/unistd/getpid.h"

namespace LIBC_NAMESPACE_DECL {

LIBC_CONSTINIT Log syslog_state = {
    Mutex(/*is_priority_inherit=*/false, /*is_recursive=*/false,
          /*is_robust=*/false, /*is_pshared=*/false),
    /*name=*/nullptr, /*options=*/0, /*mask=*/LOG_UPTO(LOG_DEBUG)};

LLVM_LIBC_FUNCTION(void, vsyslog,
                   (int priority, const char *__restrict format,
                    va_list arguments)) {
  // %m in the format is about this.
  const int saved_errno = libc_errno;
  // As POSIX has it for a program without openlog, no name is no fault.
  char line[2048];
  size_t used = 0;
  const auto add = [&](cpp::string_view text) {
    const size_t room = sizeof(line) - 1 - used;
    const size_t length = text.size() < room ? text.size() : room;
    inline_memcpy(line + used, text.data(), length);
    used += length;
  };

  cpp::lock_guard lock(syslog_state.mutex);
  if ((syslog_state.mask & LOG_MASK(LOG_PRI(priority))) == 0)
    return;
  if (syslog_state.name != nullptr)
    add(syslog_state.name);
  if (syslog_state.options & LOG_PID) {
    const IntegerToString<pid_t> pid(LIBC_NAMESPACE::getpid());
    add("[");
    add(pid.view());
    add("]");
  }
  if (used != 0)
    add(": ");

  libc_errno = saved_errno;
  const int length = LIBC_NAMESPACE::vsnprintf(line + used, sizeof(line) - used,
                                               format, arguments);
  if (length > 0) {
    // What does not fit is cut off.
    const size_t room = sizeof(line) - 1 - used;
    used +=
        static_cast<size_t>(length) < room ? static_cast<size_t>(length) : room;
  }
  if (used == 0 || line[used - 1] != '\n')
    line[used++] = '\n';
  // One write, so that lines of several threads do not mix.
  (void)unaos_syscalls::write(STDERR_FILENO, line, used);
  libc_errno = saved_errno;
}

} // namespace LIBC_NAMESPACE_DECL
