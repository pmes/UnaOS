//===-- Implementation of crt1 for UnaOS ----------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "hdr/stdint_proxy.h"
#include "hdr/sys_mman_macros.h"
#include "hdr/types/size_t.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/getrandom.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/mmap.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/munmap.h"
#include "src/__support/macros/config.h"
#include "src/__support/threads/thread.h"
#include "src/__support/threads/unaos/tls.h"
#include "src/stdlib/atexit.h"
#include "src/stdlib/exit.h"
#include "src/unistd/environ.h"

#include <sys/syscall.h> // For syscall numbers.
#include <unaos/param.h> // For EXEC_PAGESIZE.

extern "C" int main(int argc, char **argv, char **envp);

extern "C" {
// These arrays are present in the .init_array and .fini_array sections.
// The symbols are inserted by linker when it sees references to them.
extern uintptr_t __preinit_array_start[];
extern uintptr_t __preinit_array_end[];
extern uintptr_t __init_array_start[];
extern uintptr_t __init_array_end[];
extern uintptr_t __fini_array_start[];
extern uintptr_t __fini_array_end[];

// The compiler names it when it registers the destructor of a static object. A
// UnaOS program is one object, whose value for it is null.
[[gnu::visibility("hidden")]] void *__dso_handle = nullptr;

// Only there if a function in the program is compiled with a stack protector.
[[gnu::weak]] extern uintptr_t __stack_chk_guard;
}

namespace LIBC_NAMESPACE_DECL {

using InitCallback = void(int, char **, char **);
using FiniCallback = void(void);

static void call_init_array_callbacks(int argc, char **argv, char **env) {
  size_t preinit_array_size = __preinit_array_end - __preinit_array_start;
  for (size_t i = 0; i < preinit_array_size; ++i)
    reinterpret_cast<InitCallback *>(__preinit_array_start[i])(argc, argv, env);
  size_t init_array_size = __init_array_end - __init_array_start;
  for (size_t i = 0; i < init_array_size; ++i)
    reinterpret_cast<InitCallback *>(__init_array_start[i])(argc, argv, env);
}

static void call_fini_array_callbacks() {
  size_t fini_array_size = __fini_array_end - __fini_array_start;
  for (size_t i = fini_array_size; i > 0; --i)
    reinterpret_cast<FiniCallback *>(__fini_array_start[i - 1])();
}

[[noreturn]] static void give_up() {
  for (;;)
    syscall_impl<long>(SYS_EXIT, 1);
}

static ThreadAttributes main_thread_attrib;

static void init_main_thread() {
  size_t size =
      (internal::tls_area_size() + EXEC_PAGESIZE - 1) & -EXEC_PAGESIZE;
  ErrorOr<void *> area = unaos_syscalls::map(size, PROT_READ | PROT_WRITE);
  if (!area)
    give_up();
  uintptr_t tp = internal::init_tls_area(area.value());
  if (syscall_impl<long>(SYS_THREAD_PTR, UNAOS_THREAD_PTR_SET, tp) < 0)
    give_up();

  main_thread_attrib.tid = syscall_impl<int>(SYS_QUERY_NUM, UNAOS_NUM_THREAD);
  main_thread_attrib.tls = reinterpret_cast<uintptr_t>(area.value());
  main_thread_attrib.tls_size = size;
  main_thread_attrib.atexit_callback_mgr =
      internal::get_thread_atexit_callback_mgr();
  self.attrib = &main_thread_attrib;
}

// The kernel keeps the environment as one block of strings, each with its null
// character. Return the array of pointers to them which C programs expect.
static char **read_environment() {
  static char *no_environment[] = {nullptr};

  auto length = unaos_syscalls::syscall_checked<size_t>(
      SYS_START_INFO, UNAOS_START_ENV, nullptr, 0);
  if (!length || length.value() == 0)
    return no_environment;

  // A string has two bytes or more, so there are at most half as many pointers
  // as bytes, and the one which ends the array.
  const size_t array_size = (length.value() / 2 + 1) * sizeof(char *);
  const size_t size =
      (array_size + length.value() + EXEC_PAGESIZE - 1) & -EXEC_PAGESIZE;
  ErrorOr<void *> memory = unaos_syscalls::map(size, PROT_READ | PROT_WRITE);
  if (!memory)
    return no_environment;

  char **environment = static_cast<char **>(memory.value());
  char *strings = static_cast<char *>(memory.value()) + array_size;
  auto copied = unaos_syscalls::syscall_checked<size_t>(
      SYS_START_INFO, UNAOS_START_ENV, strings, length.value());
  if (!copied || copied.value() != length.value() ||
      strings[length.value() - 1] != '\0') {
    unaos_syscalls::munmap(memory.value(), size);
    return no_environment;
  }

  size_t count = 0;
  for (size_t i = 0; i < length.value(); ++i) {
    // An empty string is no variable.
    if (strings[i] == '\0')
      continue;
    environment[count++] = &strings[i];
    while (strings[i] != '\0')
      ++i;
  }
  environment[count] = nullptr;
  return environment;
}

[[noreturn]] static void do_start() {
  // Nothing before this may use a thread local variable. That includes errno.
  init_main_thread();

  if (&__stack_chk_guard != nullptr &&
      !unaos_syscalls::getrandom(&__stack_chk_guard, sizeof(__stack_chk_guard),
                                 0))
    give_up();

  static char *no_arguments[] = {nullptr};
  int argc = 0;
  char **argv = no_arguments;
  auto *args = reinterpret_cast<unaos_args_page *>(UNAOS_ARGS_PAGE);
  if (args->magic == UNAOS_ARGS_MAGIC) {
    argc = static_cast<int>(args->argc);
    argv = args->argv;
  }

  // Initialize the POSIX global declared in unistd.h
  environ = read_environment();

  // We want the fini array callbacks to be run after other atexit
  // callbacks are run. So, we register them before running the init
  // array callbacks as they can potentially register their own atexit
  // callbacks.
  atexit(&call_fini_array_callbacks);

  call_init_array_callbacks(argc, argv, environ);

  exit(main(argc, argv, environ));
}

} // namespace LIBC_NAMESPACE_DECL

// The kernel enters with an aligned stack and nothing in the registers.
extern "C" [[gnu::naked, noreturn]] void _start() {
#ifdef LIBC_TARGET_ARCH_IS_X86_64
  asm("xorl %%ebp, %%ebp\n\t"
      "andq $-16, %%rsp\n\t"
      "callq %P0"
      :
      : "i"(&LIBC_NAMESPACE::do_start));
#else
#error "_start is not implemented for this architecture"
#endif
}
