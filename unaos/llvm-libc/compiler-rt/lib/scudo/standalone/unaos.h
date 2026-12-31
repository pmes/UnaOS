//===-- unaos.h -------------------------------------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef SCUDO_UNAOS_H_
#define SCUDO_UNAOS_H_

#include "platform.h"

#if SCUDO_UNAOS

namespace scudo {

// MapPlatformData is unused on UnaOS, define it as a minimally sized structure.
struct MapPlatformData {};

} // namespace scudo

#endif // SCUDO_UNAOS

#endif // SCUDO_UNAOS_H_
