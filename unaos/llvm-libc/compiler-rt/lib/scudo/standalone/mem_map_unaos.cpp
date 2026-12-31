//===-- mem_map_unaos.cpp ---------------------------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "platform.h"

#if SCUDO_UNAOS

#include "mem_map_unaos.h"

#include "common.h"
#include "internal_defs.h"
#include "report_linux.h"

#include <errno.h>
#include <string.h>
#include <sys/mman.h>

namespace scudo {

bool MemMapUnaOS::mapImpl(uptr Addr, uptr Size, UNUSED const char *Name,
                          uptr Flags) {
  // The kernel chooses the address.
  if (Addr) {
    if (Flags & MAP_ALLOWNOMEM)
      return false;
    reportMapFixedError(Addr, 0);
  }

  const int Prot =
      (Flags & MAP_NOACCESS) ? PROT_NONE : (PROT_READ | PROT_WRITE);
  void *P = mmap(nullptr, Size, Prot, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
  if (P == MAP_FAILED) {
    if (!(Flags & MAP_ALLOWNOMEM) || errno != ENOMEM)
      reportMapError(errno == ENOMEM ? Size : 0);
    return false;
  }

  MapBase = reinterpret_cast<uptr>(P);
  MapCapacity = Size;
  return true;
}

void MemMapUnaOS::unmapImpl(uptr Addr, uptr Size) {
  // If we unmap all the pages, also mark `MapBase` to 0 to indicate invalid
  // status.
  if (Size == MapCapacity) {
    MapBase = MapCapacity = 0;
  } else {
    // This is partial unmap and is unmapping the pages from the beginning,
    // shift `MapBase` to the new base.
    if (MapBase == Addr)
      MapBase = Addr + Size;
    MapCapacity -= Size;
  }

  if (munmap(reinterpret_cast<void *>(Addr), Size) != 0)
    reportUnmapError(Addr, Size);
}

// The allocator does this with pages which it mapped with MAP_NOACCESS. They
// count as used memory from here on, and are zero.
bool MemMapUnaOS::remapImpl(uptr Addr, uptr Size, UNUSED const char *Name,
                            uptr Flags) {
  const int Prot =
      (Flags & MAP_NOACCESS) ? PROT_NONE : (PROT_READ | PROT_WRITE);
  if (mprotect(reinterpret_cast<void *>(Addr), Size, Prot) != 0) {
    if (!(Flags & MAP_ALLOWNOMEM) || errno != ENOMEM)
      reportProtectError(Addr, Size, Prot);
    return false;
  }
  return true;
}

void MemMapUnaOS::setMemoryPermissionImpl(uptr Addr, uptr Size, uptr Flags) {
  const int Prot =
      (Flags & MAP_NOACCESS) ? PROT_NONE : (PROT_READ | PROT_WRITE);
  if (mprotect(reinterpret_cast<void *>(Addr), Size, Prot) != 0)
    reportProtectError(Addr, Size, Prot);
}

void MemMapUnaOS::releaseAndZeroPagesToOSImpl(uptr From, uptr Size) {
  memset(reinterpret_cast<void *>(From), 0, Size);
}

bool ReservedMemoryUnaOS::createImpl(uptr Addr, uptr Size, const char *Name,
                                     uptr Flags) {
  ReservedMemoryUnaOS::MemMapT MemMap;
  if (!MemMap.map(Addr, Size, Name, Flags | MAP_NOACCESS))
    return false;

  MapBase = MemMap.getBase();
  MapCapacity = MemMap.getCapacity();

  return true;
}

void ReservedMemoryUnaOS::releaseImpl() {
  if (munmap(reinterpret_cast<void *>(getBase()), getCapacity()) != 0)
    reportUnmapError(getBase(), getCapacity());
}

ReservedMemoryUnaOS::MemMapT ReservedMemoryUnaOS::dispatchImpl(uptr Addr,
                                                               uptr Size) {
  return ReservedMemoryUnaOS::MemMapT(Addr, Size);
}

} // namespace scudo

#endif // SCUDO_UNAOS
