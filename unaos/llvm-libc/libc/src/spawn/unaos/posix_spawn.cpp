//===-- UnaOS implementation of posix_spawn -------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/spawn/posix_spawn.h"
#include "hdr/errno_macros.h"
#include "hdr/limits_macros.h"
#include "hdr/stdint_proxy.h"
#include "src/__support/CPP/new.h"
#include "src/__support/CPP/string_view.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/close.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/full_path.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/getcwd.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/open.h"
#include "src/__support/alloc-checker.h"
#include "src/__support/common.h"
#include "src/__support/macros/config.h"
#include "src/spawn/file_actions.h"

#include <spawn.h>
#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {

namespace {

// What will be the first three descriptors of the child. It gets no others, so
// the file actions are worked out here, before it exists.
class ChildStreams {
  struct Stream {
    unsigned long long handle;
    bool opened; // For the child, by apply().
  };
  Stream streams[3] = {{0, false}, {1, false}, {2, false}};

  // Close what was opened for stream |i| if no other stream has it.
  void release(int i) {
    if (!streams[i].opened)
      return;
    for (int j = 0; j < 3; ++j)
      if (j != i && streams[j].opened && streams[j].handle == streams[i].handle)
        return;
    unaos_syscalls::close(static_cast<int>(streams[i].handle));
  }

  void set(int i, Stream stream) {
    if (stream.handle == streams[i].handle)
      return;
    release(i);
    streams[i] = stream;
  }

public:
  ChildStreams() = default;
  ChildStreams(const ChildStreams &) = delete;
  ~ChildStreams() {
    for (int i = 0; i < 3; ++i) {
      release(i);
      streams[i].opened = false;
    }
  }

  unsigned long long get(int i) const { return streams[i].handle; }

  // Return 0 on success or an error value on failure.
  int apply(const posix_spawn_file_actions_t *file_actions) {
    if (file_actions == nullptr)
      return 0;
    auto *action =
        reinterpret_cast<BaseSpawnFileAction *>(file_actions->__front);
    for (; action != nullptr; action = action->next) {
      switch (action->type) {
      case BaseSpawnFileAction::OPEN: {
        auto *open = reinterpret_cast<SpawnFileOpenAction *>(action);
        if (open->fd < 0 || open->fd > 2)
          return ENOTSUP;
        auto fd = unaos_syscalls::open(open->path, open->oflag);
        if (!fd)
          return fd.error();
        set(open->fd, {static_cast<unsigned long long>(fd.value()), true});
        break;
      }
      case BaseSpawnFileAction::CLOSE: {
        auto *close = reinterpret_cast<SpawnFileCloseAction *>(action);
        if (close->fd < 0)
          return EBADF;
        // The child does not get the others anyway.
        if (close->fd <= 2)
          set(close->fd, {UNAOS_HANDLE_NULL, false});
        break;
      }
      case BaseSpawnFileAction::DUP2: {
        auto *dup2 = reinterpret_cast<SpawnFileDup2Action *>(action);
        if (dup2->fd < 0)
          return EBADF;
        if (dup2->newfd < 0 || dup2->newfd > 2)
          return ENOTSUP;
        set(dup2->newfd,
            dup2->fd <= 2
                ? streams[dup2->fd]
                : Stream{static_cast<unsigned long long>(dup2->fd), false});
        break;
      }
      }
    }
    return 0;
  }
};

unaos_spawn_arg to_spawn_arg(cpp::string_view string) {
  return {reinterpret_cast<uintptr_t>(string.data()), string.size()};
}

size_t count(char *const *strings) {
  size_t length = 0;
  if (strings != nullptr)
    while (strings[length] != nullptr)
      ++length;
  return length;
}

} // anonymous namespace

LLVM_LIBC_FUNCTION(int, posix_spawn,
                   (pid_t *__restrict pid, const char *__restrict path,
                    const posix_spawn_file_actions_t *file_actions,
                    const posix_spawnattr_t *__restrict,
                    char *const *__restrict argv,
                    char *const *__restrict envp)) {
  ChildStreams streams;
  if (int error = streams.apply(file_actions); error != 0)
    return error;

  unaos_syscalls::FullPath full_path;
  auto program = full_path.resolve(path);
  if (!program)
    return program.error();

  const size_t argc = count(argv);
  const size_t envc = count(envp);
  AllocChecker ac;
  auto *strings = new (ac) unaos_spawn_arg[argc + envc];
  if (!ac)
    return ENOMEM;
  for (size_t i = 0; i < argc; ++i)
    strings[i] = to_spawn_arg(argv[i]);
  for (size_t i = 0; i < envc; ++i)
    strings[argc + i] = to_spawn_arg(envp[i]);

  // A program without a current folder starts another one without.
  char cwd[PATH_MAX];
  auto cwd_length = unaos_syscalls::getcwd(cwd, PATH_MAX);

  unaos_spawn_req request = {};
  request.path = to_spawn_arg(program.value());
  request.args = reinterpret_cast<uintptr_t>(strings);
  request.args_len = argc;
  request.env = reinterpret_cast<uintptr_t>(strings + argc);
  request.env_len = envc;
  if (cwd_length)
    request.cwd = to_spawn_arg(cwd);
  for (int i = 0; i < 3; ++i)
    request.stdio[i] = streams.get(i);

  auto child = unaos_syscalls::syscall_checked<pid_t>(SYS_SPAWN_REQ, &request,
                                                      sizeof(request));
  delete[] strings;
  if (!child)
    return child.error();
  if (pid != nullptr)
    *pid = child.value();
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
