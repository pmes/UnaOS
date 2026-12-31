//===-- unaos.cpp -----------------------------------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "platform.h"

#if SCUDO_UNAOS

#include "common.h"
#include "internal_defs.h"
#include "mem_map.h"
#include "mutex.h"
#include "string_utils.h"

#include <stdlib.h>
#include <string.h>
#include <sys/random.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

namespace scudo {

uptr getPageSize() { return static_cast<uptr>(sysconf(_SC_PAGESIZE)); }

void NORETURN die() { abort(); }

// TODO: Will be deprecated. Use the interfaces in MemMapUnaOS instead.
void *map(void *Addr, uptr Size, const char *Name, uptr Flags,
          UNUSED MapPlatformData *Data) {
  MemMapUnaOS MemMap;
  if (!MemMap.map(reinterpret_cast<uptr>(Addr), Size, Name, Flags))
    return nullptr;
  return reinterpret_cast<void *>(MemMap.getBase());
}

// TODO: Will be deprecated. Use the interfaces in MemMapUnaOS instead.
void unmap(void *Addr, uptr Size, UNUSED uptr Flags,
           UNUSED MapPlatformData *Data) {
  MemMapUnaOS MemMap(reinterpret_cast<uptr>(Addr), Size);
  MemMap.unmap(MemMap.getBase(), Size);
}

// TODO: Will be deprecated. Use the interfaces in MemMapUnaOS instead.
void setMemoryPermission(uptr Addr, uptr Size, uptr Flags,
                         UNUSED MapPlatformData *Data) {
  MemMapUnaOS(Addr, Size).setMemoryPermission(Addr, Size, Flags);
}

// TODO: Will be deprecated. Use the interfaces in MemMapUnaOS instead.
void releasePagesToOS(uptr BaseAddress, uptr Offset, uptr Size,
                      UNUSED MapPlatformData *Data) {
  MemMapUnaOS(BaseAddress, Offset + Size)
      .releasePagesToOS(BaseAddress + Offset, Size);
}

const char *getEnv(const char *Name) { return getenv(Name); }

namespace {
enum State : u32 { Unlocked = 0, Locked = 1, Sleeping = 2 };
}

bool HybridMutex::tryLock() {
  return atomic_compare_exchange_strong(&M, Unlocked, Locked,
                                        memory_order_acquire) == Unlocked;
}

// The following is based on https://akkadia.org/drepper/futex.pdf.
void HybridMutex::lockSlow() {
  u32 V = atomic_compare_exchange_strong(&M, Unlocked, Locked,
                                         memory_order_acquire);
  if (V == Unlocked)
    return;
  if (V != Sleeping)
    V = atomic_exchange(&M, Sleeping, memory_order_acquire);
  while (V != Unlocked) {
    syscall(SYS_FUTEX_WAIT_FOR, reinterpret_cast<uptr>(&M), Sleeping,
            UNAOS_NO_TIMEOUT);
    V = atomic_exchange(&M, Sleeping, memory_order_acquire);
  }
}

void HybridMutex::unlock() {
  if (atomic_fetch_sub(&M, 1U, memory_order_release) != Locked) {
    atomic_store(&M, Unlocked, memory_order_release);
    syscall(SYS_FUTEX, reinterpret_cast<uptr>(&M), UNAOS_FUTEX_WAKE, 1);
  }
}

void HybridMutex::assertHeldImpl() {
  CHECK(atomic_load(&M, memory_order_acquire) != Unlocked);
}

u64 getMonotonicTime() {
  timespec TS;
  clock_gettime(CLOCK_MONOTONIC, &TS);
  return static_cast<u64>(TS.tv_sec) * (1000ULL * 1000 * 1000) +
         static_cast<u64>(TS.tv_nsec);
}

u64 getMonotonicTimeFast() { return getMonotonicTime(); }

u32 getNumberOfCPUs() {
  const long Number = sysconf(_SC_NPROCESSORS_ONLN);
  return Number > 0 ? static_cast<u32>(Number) : 0;
}

u32 getThreadID() {
  return static_cast<u32>(syscall(SYS_QUERY_NUM, UNAOS_NUM_THREAD));
}

// The kernel's random numbers never block.
bool getRandom(void *Buffer, uptr Length, UNUSED bool Blocking) {
  if (!Buffer || !Length || Length > MaxRandomLength)
    return false;
  return getrandom(Buffer, Length, 0) == static_cast<ssize_t>(Length);
}

void outputRaw(const char *Buffer) {
  (void)write(STDERR_FILENO, Buffer, strlen(Buffer));
}

void setAbortMessage(UNUSED const char *Message) {}

} // namespace scudo

#endif // SCUDO_UNAOS
