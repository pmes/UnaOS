//===--- UnaOS.cpp - UnaOS ToolChain Implementation -------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "UnaOS.h"
#include "clang/Driver/CommonArgs.h"
#include "clang/Driver/Compilation.h"
#include "clang/Driver/Driver.h"
#include "clang/Options/Options.h"
#include "llvm/Option/ArgList.h"
#include "llvm/Support/Path.h"
#include "llvm/Support/VirtualFileSystem.h"
#include <string>

using namespace clang::driver;
using namespace clang::driver::toolchains;
using namespace clang;
using namespace llvm::opt;

/// Whether a program is a static PIE, which the kernel relocates, without
/// -static-pie or -no-pie. With -no-pie it is linked for a fixed address.
static constexpr bool StaticPIEDefault = true;

/// Where the kernel puts a program that is linked for a fixed address.
static const char *getImageBase(const llvm::Triple &Triple) {
  return Triple.isAArch64() ? "--image-base=0x7840200000"
                            : "--image-base=0x10000200000";
}

void tools::unaos::Linker::ConstructJob(Compilation &C, const JobAction &JA,
                                        const InputInfo &Output,
                                        const InputInfoList &Inputs,
                                        const ArgList &Args,
                                        const char *LinkingOutput) const {
  const auto &TC = static_cast<const toolchains::UnaOS &>(getToolChain());
  const Driver &D = TC.getDriver();
  const bool IsRelocatable = Args.hasArg(options::OPT_r);
  const bool IsNoPIE = Args.hasArg(options::OPT_no_pie);
  const bool IsStaticPIE =
      getStaticPIE(Args, TC) || (StaticPIEDefault && !IsNoPIE);
  ArgStringList CmdArgs;

  // Silence warning for "clang -g foo.o -o foo"
  Args.ClaimAllArgs(options::OPT_g_Group);
  // and "clang -emit-llvm foo.o -o foo"
  Args.ClaimAllArgs(options::OPT_emit_llvm);
  // and for "clang -w foo.o -o foo". Other warning options are already
  // handled somewhere else.
  Args.ClaimAllArgs(options::OPT_w);

  // There is no dynamic linker.
  if (const Arg *A = Args.getLastArg(options::OPT_shared, options::OPT_pie))
    D.Diag(diag::err_drv_unsupported_opt_for_target)
        << A->getAsString(Args) << TC.getTriple().str();

  if (!D.SysRoot.empty())
    CmdArgs.push_back(Args.MakeArgString("--sysroot=" + D.SysRoot));

  if (IsRelocatable) {
    CmdArgs.push_back("-r");
  } else {
    CmdArgs.push_back("-static");
    if (IsStaticPIE) {
      CmdArgs.push_back("-pie");
      CmdArgs.push_back("--no-dynamic-linker");
      CmdArgs.push_back("-z");
      CmdArgs.push_back("text");
    } else {
      CmdArgs.push_back(getImageBase(TC.getTriple()));
    }
    CmdArgs.push_back("-z");
    CmdArgs.push_back("max-page-size=0x1000");
    // The kernel reads the size of the first thread's stack from PT_GNU_STACK.
    CmdArgs.push_back("-z");
    CmdArgs.push_back("stack-size=0x100000");
    CmdArgs.push_back("--eh-frame-hdr");
  }

  assert((Output.isFilename() || Output.isNothing()) && "Invalid output.");
  if (Output.isFilename()) {
    CmdArgs.push_back("-o");
    CmdArgs.push_back(Output.getFilename());
  }

  // The C library runs the constructors itself: no crtbegin.o or crtend.o. The
  // kernel relocates a static PIE, so crt1.o serves it too.
  if (!Args.hasArg(options::OPT_nostdlib, options::OPT_nostartfiles,
                   options::OPT_r))
    CmdArgs.push_back(Args.MakeArgString(TC.GetFilePath("crt1.o")));

  Args.addAllArgs(CmdArgs, {options::OPT_L, options::OPT_u});

  TC.AddFilePathLibArgs(Args, CmdArgs);

  if (auto LTO = TC.getLTOMode(Args); LTO != LTOK_None)
    addLTOOptions(TC, Args, CmdArgs, Output, Inputs, LTO == LTOK_Thin);

  Args.addAllArgs(CmdArgs,
                  {options::OPT_T_Group, options::OPT_s, options::OPT_t});

  addLinkerCompressDebugSectionsOption(TC, Args, CmdArgs);

  AddLinkerInputs(TC, Inputs, Args, CmdArgs, JA);

  // Sample this option first so it is claimed even under -nostdlib et al.
  bool NoLibC = Args.hasArg(options::OPT_nolibc);
  if (!Args.hasArg(options::OPT_nostdlib, options::OPT_nodefaultlibs,
                   options::OPT_r)) {
    if (D.CCCIsCXX() && TC.ShouldLinkCXXStdlib(Args)) {
      TC.AddCXXStdlibLibArgs(Args, CmdArgs);
      CmdArgs.push_back("-lm");
    }

    AddRunTimeLibs(TC, D, CmdArgs, Args);

    if (!NoLibC)
      CmdArgs.push_back("-lc");
  }

  // Silence warnings when linking C code with a C++ '-stdlib' argument.
  Args.ClaimAllArgs(options::OPT_stdlib_EQ);
  // Threads are part of the C library, and every program is static.
  Args.ClaimAllArgs(options::OPT_pthread);
  Args.ClaimAllArgs(options::OPT_static);

  const char *Exec = Args.MakeArgString(TC.GetLinkerPath());
  C.addCommand(std::make_unique<Command>(JA, *this,
                                         ResponseFileSupport::AtFileCurCP(),
                                         Exec, CmdArgs, Inputs, Output));
}

/// UnaOS - UnaOS tool chain which can call as(1) and ld(1) directly.

UnaOS::UnaOS(const Driver &D, const llvm::Triple &Triple, const ArgList &Args)
    : Generic_ELF(D, Triple, Args) {
  if (!D.SysRoot.empty())
    getFilePaths().push_back(concat(D.SysRoot, "/lib"));
}

Tool *UnaOS::buildLinker() const { return new tools::unaos::Linker(*this); }

void UnaOS::addClangTargetOptions(const ArgList &DriverArgs,
                                  ArgStringList &CC1Args, BoundArch BA,
                                  Action::OffloadKind DeviceOffloadKind) const {
  Generic_ELF::addClangTargetOptions(DriverArgs, CC1Args, BA,
                                     DeviceOffloadKind);

  // The ABI has no red zone.
  if (getTriple().isX86() &&
      !DriverArgs.hasArg(options::OPT_mred_zone, options::OPT_mno_red_zone))
    CC1Args.push_back("-disable-red-zone");

  // The address of an undefined weak function is 0, which a direct call from
  // the program's address does not reach. The linker turns the indirect calls
  // to all others into direct ones.
  if (getTriple().isX86() &&
      !DriverArgs.hasArg(options::OPT_fplt, options::OPT_fno_plt))
    CC1Args.push_back("-fno-plt");
}

void UnaOS::AddClangSystemIncludeArgs(const ArgList &DriverArgs,
                                      ArgStringList &CC1Args) const {
  const Driver &D = getDriver();

  if (DriverArgs.hasArg(options::OPT_nostdinc))
    return;

  if (!DriverArgs.hasArg(options::OPT_nobuiltininc))
    addSystemInclude(DriverArgs, CC1Args, concat(D.ResourceDir, "/include"));

  if (DriverArgs.hasArg(options::OPT_nostdlibinc))
    return;

  if (!D.SysRoot.empty()) {
    addExternCSystemInclude(DriverArgs, CC1Args, concat(D.SysRoot, "/include"));
    return;
  }

  // Without a sysroot, the C library is the one installed next to the compiler.
  if (std::optional<std::string> Path = getStdlibIncludePath())
    addExternCSystemInclude(DriverArgs, CC1Args, *Path);
}
