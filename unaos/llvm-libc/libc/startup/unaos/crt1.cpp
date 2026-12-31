//===-- Implementation of crt1 for UnaOS ----------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "config/app.h"
#include "hdr/stdint_proxy.h"
#include "hdr/sys_mman_macros.h"
#include "hdr/types/size_t.h"
#include "src/__support/OSUtil/path.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/getrandom.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/mmap.h"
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

AppProperties app;

LIBC_INLINE static size_t round_to_page(size_t size) {
  return (size + EXEC_PAGESIZE - 1) & -EXEC_PAGESIZE;
}

static ThreadAttributes main_thread_attrib;

static void init_main_thread() {
  size_t size = round_to_page(internal::tls_area_size());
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

// The arguments and the environment.
struct StartStrings {
  int count = 0;
  // Ends with a null pointer.
  char **array = nullptr;
};

// The kernel keeps the strings which the program was started with as one block,
// each with its null character. C programs expect an array of pointers to them.
// Both stay as long as the program runs.
static bool read_start_strings(int which, StartStrings &result) {
  auto length = unaos_syscalls::syscall_checked<size_t>(SYS_START_INFO, which,
                                                        nullptr, 0);
  if (!length)
    return false;

  const size_t size = length.value();
  char *strings = nullptr;
  size_t count = 0;
  if (size > 0) {
    ErrorOr<void *> memory =
        unaos_syscalls::map(round_to_page(size), PROT_READ | PROT_WRITE);
    if (!memory)
      give_up();
    strings = static_cast<char *>(memory.value());
    auto copied = unaos_syscalls::syscall_checked<size_t>(SYS_START_INFO, which,
                                                          strings, size);
    if (!copied || copied.value() != size || strings[size - 1] != '\0')
      give_up();
    for (size_t i = 0; i < size; ++i)
      if (strings[i] == '\0')
        ++count;
  }

  ErrorOr<void *> memory = unaos_syscalls::map(
      round_to_page((count + 1) * sizeof(char *)), PROT_READ | PROT_WRITE);
  if (!memory)
    give_up();
  result.array = static_cast<char **>(memory.value());
  for (size_t i = 0; i < count; ++i) {
    result.array[i] = strings;
    while (*strings++ != '\0')
      ;
  }
  result.array[count] = nullptr;
  result.count = static_cast<int>(count);
  return true;
}

[[noreturn]] static void do_start() {
  // Nothing before this may use a thread local variable. That includes errno.
  init_main_thread();

  if (&__stack_chk_guard != nullptr &&
      !unaos_syscalls::getrandom(&__stack_chk_guard, sizeof(__stack_chk_guard),
                                 0))
    give_up();

  StartStrings args;
  if (!read_start_strings(UNAOS_START_ARGS, args)) {
    // A kernel without the call puts all of them on a page.
    auto *page = reinterpret_cast<unaos_args_page *>(UNAOS_ARGS_PAGE);
    if (page->magic != UNAOS_ARGS_MAGIC)
      give_up();
    args.count = static_cast<int>(page->argc);
    args.array = page->argv;
  }

  if (args.count > 0) {
    app.program_name = args.array[0];
    for (const char *c = args.array[0]; *c != '\0'; ++c)
      if (*c == path::SEPARATOR)
        app.program_name = c + 1;
  }

  // Initialize the POSIX global declared in unistd.h
  static char *no_environment[] = {nullptr};
  StartStrings env;
  environ =
      read_start_strings(UNAOS_START_ENV, env) ? env.array : no_environment;
  app.env_ptr = reinterpret_cast<uintptr_t *>(environ);

  // We want the fini array callbacks to be run after other atexit
  // callbacks are run. So, we register them before running the init
  // array callbacks as they can potentially register their own atexit
  // callbacks.
  atexit(&call_fini_array_callbacks);

  call_init_array_callbacks(args.count, args.array, environ);

  exit(main(args.count, args.array, environ));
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
#elif defined(LIBC_TARGET_ARCH_IS_AARCH64)
  asm("mov x29, #0\n\t"
      "mov x30, #0\n\t"
      "mov x9, sp\n\t"
      "and sp, x9, #-16\n\t"
      "b %0"
      :
      : "S"(&LIBC_NAMESPACE::do_start));
#else
#error "_start is not implemented for this architecture"
#endif
}
