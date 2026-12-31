//===-- mem_map_unaos.h -----------------------------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef SCUDO_MEM_MAP_UNAOS_H_
#define SCUDO_MEM_MAP_UNAOS_H_

#include "platform.h"

#if SCUDO_UNAOS

#include "common.h"
#include "mem_map_base.h"

namespace scudo {

class MemMapUnaOS final : public MemMapBase<MemMapUnaOS> {
public:
  constexpr MemMapUnaOS() = default;
  MemMapUnaOS(uptr Base, uptr Capacity)
      : MapBase(Base), MapCapacity(Capacity) {}

  // Impls for base functions.
  bool mapImpl(uptr Addr, uptr Size, const char *Name, uptr Flags = 0);
  void unmapImpl(uptr Addr, uptr Size);
  bool remapImpl(uptr Addr, uptr Size, const char *Name, uptr Flags = 0);
  void setMemoryPermissionImpl(uptr Addr, uptr Size, uptr Flags);
  // Memory counts from the time it is made accessible, touched or not. To give
  // it back is to make it inaccessible, and the allocator does not expect that
  // of blocks which it may hand out at any time. So the pages stay.
  void releasePagesToOSImpl(UNUSED uptr From, UNUSED uptr Size) {}
  void releaseAndZeroPagesToOSImpl(uptr From, uptr Size);
  uptr getBaseImpl() { return MapBase; }
  uptr getCapacityImpl() { return MapCapacity; }
  // Not supported.
  s64 getResidentPagesImpl(UNUSED uptr From, UNUSED uptr Size) { return -1; }

private:
  uptr MapBase = 0;
  uptr MapCapacity = 0;
};

// This will be deprecated when every allocator has been supported by each
// platform's `MemMap` implementation.
class ReservedMemoryUnaOS final
    : public ReservedMemory<ReservedMemoryUnaOS, MemMapUnaOS> {
public:
  // The following two are the Impls for function in `MemMapBase`.
  uptr getBaseImpl() { return MapBase; }
  uptr getCapacityImpl() { return MapCapacity; }

  // These threes are specific to `ReservedMemory`.
  bool createImpl(uptr Addr, uptr Size, const char *Name, uptr Flags);
  void releaseImpl();
  MemMapT dispatchImpl(uptr Addr, uptr Size);

private:
  uptr MapBase = 0;
  uptr MapCapacity = 0;
};

} // namespace scudo

#endif // SCUDO_UNAOS

#endif // SCUDO_MEM_MAP_UNAOS_H_
