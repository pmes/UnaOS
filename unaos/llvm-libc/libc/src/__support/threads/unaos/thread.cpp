//===-- Implementation of a UnaOS thread class ----------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/__support/threads/thread.h"
#include "hdr/errno_macros.h"
#include "hdr/stdint_proxy.h"
#include "hdr/sys_mman_macros.h" // For PROT_* definitions.
#include "src/__support/CPP/atomic.h"
#include "src/__support/CPP/new.h"
#include "src/__support/CPP/string_view.h"
#include "src/__support/CPP/stringstream.h"
#include "src/__support/OSUtil/syscall.h" // For syscall functions.
#include "src/__support/OSUtil/unaos/syscall_wrappers/mmap.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/mprotect.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/munmap.h"
#include "src/__support/common.h"
#include "src/__support/error_or.h"
#include "src/__support/macros/config.h"
#include "src/__support/threads/futex_utils.h"
#include "src/__support/threads/unaos/tls.h"

#include <sys/syscall.h> // For syscall numbers.
#include <unaos/param.h> // For EXEC_PAGESIZE.

namespace LIBC_NAMESPACE_DECL {

static constexpr size_t NAME_SIZE_MAX = 16; // Includes the null terminator

// What a thread is started with, and what is left of it for the thread which
// joins it. It has a mapping of its own: the kernel unmaps the stack and the
// TLS area of a thread when the thread has ended.
struct ThreadRecord {
  ThreadAttributes attrib;
  ThreadRunner runner;
  void *arg;

  // The kernel's name for the thread. Set before |started| becomes 1.
  unsigned long long handle = 0;
  Futex started = 0;

  // The kernel does not keep names for threads.
  char name[NAME_SIZE_MAX] = {};
};

static_assert(sizeof(ThreadRecord) <= EXEC_PAGESIZE);

LIBC_INLINE static ThreadRecord *get_record(ThreadAttributes *attrib) {
  return static_cast<ThreadRecord *>(attrib->platform_data);
}

LIBC_INLINE static void free_record(ThreadRecord *record) {
  unaos_syscalls::munmap(record, EXEC_PAGESIZE);
}

static constexpr ErrorOr<size_t> add_no_overflow(size_t lhs, size_t rhs) {
  if (lhs > SIZE_MAX - rhs)
    return Error{EINVAL};
  return lhs + rhs;
}

static constexpr ErrorOr<size_t> round_to_page(size_t v) {
  auto vp_or_err = add_no_overflow(v, EXEC_PAGESIZE - 1);
  if (!vp_or_err)
    return vp_or_err;

  return vp_or_err.value() & -EXEC_PAGESIZE;
}

[[noreturn]] static void start_thread(ThreadRecord *record) {
  // Another thread writes the record until this.
  while (record->started.load(cpp::MemoryOrder::ACQUIRE) == 0)
    record->started.wait(0);

  ThreadAttributes *attrib = &record->attrib;
  self.attrib = attrib;
  attrib->atexit_callback_mgr = internal::get_thread_atexit_callback_mgr();
  attrib->tid = syscall_impl<int>(SYS_QUERY_NUM, UNAOS_NUM_THREAD);

  if (attrib->style == ThreadStyle::POSIX)
    thread_exit(ThreadReturnValue(record->runner.posix_runner(record->arg)),
                ThreadStyle::POSIX);
  else
    thread_exit(ThreadReturnValue(record->runner.stdc_runner(record->arg)),
                ThreadStyle::STDC);
}

// The kernel enters here with the record in the register of the first argument
// and an aligned stack. On x86_64 the call aligns it as a function expects it.
[[gnu::naked]] static void thread_entry() {
#ifdef LIBC_TARGET_ARCH_IS_X86_64
  asm("xorl %%ebp, %%ebp\n\t"
      "callq %P0"
      :
      : "i"(&start_thread));
#elif defined(LIBC_TARGET_ARCH_IS_AARCH64)
  asm("mov x29, #0\n\t"
      "mov x30, #0\n\t"
      "b %0"
      :
      : "S"(&start_thread));
#else
#error "Threads are not implemented for this architecture"
#endif
}

int Thread::run(ThreadStyle style, ThreadRunner runner, void *arg, void *stack,
                size_t stacksize, size_t guardsize, bool detached) {
  const bool owned_stack = stack == nullptr;
  if (owned_stack) {
    if (stacksize == 0)
      stacksize = DEFAULT_STACKSIZE;
    auto round_or_err = round_to_page(guardsize);
    if (!round_or_err)
      return round_or_err.error();
    guardsize = round_or_err.value();

    round_or_err = round_to_page(stacksize);
    if (!round_or_err)
      return round_or_err.error();
    stacksize = round_or_err.value();
  } else {
    guardsize = 0;
    uintptr_t stackaddr = reinterpret_cast<uintptr_t>(stack);
    if (stackaddr % STACK_ALIGNMENT != 0 ||
        (stackaddr + stacksize) % STACK_ALIGNMENT != 0)
      return EINVAL;
  }

  ErrorOr<void *> page =
      unaos_syscalls::map(EXEC_PAGESIZE, PROT_READ | PROT_WRITE);
  if (!page)
    return page.error();
  auto *record = new (page.value()) ThreadRecord();

  // The guard, the stack and the TLS area are one mapping, in this order. If
  // the caller brought the stack, the TLS area is all of it.
  ErrorOr<size_t> tls_size = round_to_page(internal::tls_area_size());
  if (!tls_size) {
    free_record(record);
    return tls_size.error();
  }
  ErrorOr<size_t> map_size = tls_size;
  if (owned_stack) {
    map_size = add_no_overflow(stacksize, guardsize);
    if (map_size)
      map_size = add_no_overflow(map_size.value(), tls_size.value());
  }
  if (!map_size) {
    free_record(record);
    return map_size.error();
  }
  ErrorOr<void *> map =
      unaos_syscalls::map(map_size.value(), PROT_READ | PROT_WRITE);
  if (!map) {
    free_record(record);
    return map.error();
  }

  char *map_start = static_cast<char *>(map.value());
  char *tls_area = map_start;
  if (owned_stack) {
    if (guardsize != 0) {
      ErrorOr<int> result =
          unaos_syscalls::mprotect(map_start, guardsize, PROT_NONE);
      if (!result) {
        unaos_syscalls::munmap(map_start, map_size.value());
        free_record(record);
        return result.error();
      }
    }
    stack = map_start + guardsize;
    tls_area += guardsize + stacksize;
  }

  ThreadAttributes &attributes = record->attrib;
  attributes.style = style;
  attributes.detach_state =
      uint32_t(detached ? DetachState::DETACHED : DetachState::JOINABLE);
  attributes.stack = stack;
  attributes.stacksize = stacksize;
  attributes.guardsize = guardsize;
  attributes.owned_stack = owned_stack;
  attributes.tls = reinterpret_cast<uintptr_t>(tls_area);
  attributes.tls_size = tls_size.value();
  attributes.platform_data = record;
  record->runner = runner;
  record->arg = arg;

  unaos_thread_start start = {};
  start.entry = reinterpret_cast<uintptr_t>(&thread_entry);
  start.stack = reinterpret_cast<uintptr_t>(stack) + stacksize;
  start.arg = reinterpret_cast<uintptr_t>(record);
  start.thread_pointer = internal::init_tls_area(tls_area);
  start.map = reinterpret_cast<uintptr_t>(map_start);
  start.map_len = map_size.value();

  // The new thread may use |attrib| as soon as it runs.
  attrib = &attributes;
  auto handle = unaos_syscalls::syscall_checked<unsigned long long>(
      SYS_THREAD_START, &start, sizeof(start));
  if (!handle) {
    attrib = nullptr;
    unaos_syscalls::munmap(map_start, map_size.value());
    free_record(record);
    return handle.error();
  }

  record->handle = handle.value();
  // From here on a detached thread may free the record. A wake at an address
  // which is gone does nothing.
  record->started.store(1, cpp::MemoryOrder::RELEASE);
  record->started.notify_one();
  if (detached)
    syscall_impl<long>(SYS_THREAD_DETACH, handle.value());
  return 0;
}

int Thread::join(ThreadReturnValue &retval) {
  // This library did not start the thread, so it cannot wait for it.
  if (attrib->platform_data == nullptr)
    return EINVAL;

  ThreadAttributes *self_attrib = internal::get_self_attributes();
  // Reject self join.
  if (self_attrib == attrib)
    return EDEADLK;

  // Do a best-effort check of concurrent/repeated join.
  ThreadAttributes *expected = nullptr;
  if (!attrib->joiner.compare_exchange_strong(expected, self_attrib,
                                              cpp::MemoryOrder::ACQ_REL))
    return EINVAL;

  // Reject mutual join.
  if (self_attrib->joiner.load(cpp::MemoryOrder::ACQUIRE) == attrib) {
    attrib->joiner.store(nullptr, cpp::MemoryOrder::RELEASE);
    return EDEADLK;
  }

  wait();

  if (attrib->style == ThreadStyle::POSIX)
    retval.posix_retval = attrib->retval.posix_retval;
  else
    retval.stdc_retval = attrib->retval.stdc_retval;

  free_record(get_record(attrib));
  return 0;
}

int Thread::detach() {
  // This library did not start the thread, and nobody can join it through it.
  if (attrib->platform_data == nullptr)
    return int(DetachType::SIMPLE);

  // When the state is DETACHED the thread frees the record.
  const unsigned long long handle = get_record(attrib)->handle;
  uint32_t joinable_state = uint32_t(DetachState::JOINABLE);
  if (attrib->detach_state.compare_exchange_strong(
          joinable_state, uint32_t(DetachState::DETACHED))) {
    syscall_impl<long>(SYS_THREAD_DETACH, handle);
    return int(DetachType::SIMPLE);
  }

  // If the thread was already detached, then the detach method should not
  // be called at all. If the thread is exiting, then we wait for it to exit
  // and free up resources.
  wait();
  free_record(get_record(attrib));
  return int(DetachType::CLEANUP);
}

// The kernel answers when the thread has ended and its stack and TLS area are
// unmapped.
void Thread::wait() {
  syscall_impl<long>(SYS_THREAD_JOIN, get_record(attrib)->handle);
}

bool Thread::operator==(const Thread &thread) const {
  return attrib == thread.attrib;
}

int Thread::set_name(const cpp::string_view &name) {
  if (name.size() >= NAME_SIZE_MAX)
    return ERANGE;
  // A thread which this library did not start has no record for a name.
  if (attrib->platform_data == nullptr)
    return ENOSYS;

  char *record_name = get_record(attrib)->name;
  for (size_t i = 0; i < name.size(); ++i)
    record_name[i] = name[i];
  record_name[name.size()] = '\0';
  return 0;
}

int Thread::get_name(cpp::StringStream &name) const {
  if (name.bufsize() < NAME_SIZE_MAX)
    return ERANGE;
  if (attrib->platform_data != nullptr)
    name << static_cast<const char *>(get_record(attrib)->name);
  name << cpp::StringStream::ENDS;
  return 0;
}

void thread_exit(ThreadReturnValue retval, ThreadStyle style) {
  ThreadAttributes *attrib = internal::get_self_attributes();

  // The very first thing we do is to call the thread's atexit callbacks.
  // These callbacks could be the ones registered by the language runtimes,
  // for example, the destructors of thread local objects. They can also
  // be destructors of the TSS objects set using API like pthread_setspecific.
  internal::call_atexit_callbacks(attrib);

  // The first thread, and a thread which this library did not start, have no
  // record.
  if (attrib->platform_data != nullptr) {
    if (style == ThreadStyle::POSIX)
      attrib->retval.posix_retval = retval.posix_retval;
    else
      attrib->retval.stdc_retval = retval.stdc_retval;

    // Nobody joins a detached thread, so it frees the record itself. The kernel
    // does the rest.
    uint32_t joinable_state = uint32_t(DetachState::JOINABLE);
    if (!attrib->detach_state.compare_exchange_strong(
            joinable_state, uint32_t(DetachState::EXITING)))
      free_record(get_record(attrib));
  }

  for (;;)
    syscall_impl<long>(SYS_THREAD_EXIT);
}

} // namespace LIBC_NAMESPACE_DECL
