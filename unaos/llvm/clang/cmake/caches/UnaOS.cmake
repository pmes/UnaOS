# This file sets up a CMakeCache for a toolchain that builds programs for UnaOS:
# clang and lld for the host, and for each UnaOS target compiler-rt's builtins,
# LLVM's C library, libunwind, libc++abi and libc++, all of them static.
#
#   cmake -G Ninja -C clang/cmake/caches/UnaOS.cmake \
#     -DUNAOS_KERNEL_HEADERS=<the folder that has unaos/syscall.h> \
#     -DUNAOS_CMAKE_MODULES=<the folder that has Platform/UnaOS.cmake> llvm
#
# CMake itself does not know UnaOS, so it needs the second folder.

set(UNAOS_TARGETS "x86_64-unknown-unaos" CACHE STRING "")
set(UNAOS_KERNEL_HEADERS "" CACHE PATH "")
set(UNAOS_CMAKE_MODULES "" CACHE PATH "")

set(CMAKE_BUILD_TYPE Release CACHE STRING "")
set(LLVM_TARGETS_TO_BUILD "AArch64;X86" CACHE STRING "")
set(LLVM_ENABLE_PROJECTS "clang;lld" CACHE STRING "")
set(LLVM_ENABLE_PER_TARGET_RUNTIME_DIR ON CACHE BOOL "")

foreach(target ${UNAOS_TARGETS})
  list(APPEND BUILTIN_TARGETS "${target}")
  set(BUILTINS_${target}_CMAKE_SYSTEM_NAME Generic CACHE STRING "")
  set(BUILTINS_${target}_CMAKE_BUILD_TYPE Release CACHE STRING "")
  set(BUILTINS_${target}_CMAKE_TRY_COMPILE_TARGET_TYPE STATIC_LIBRARY CACHE STRING "")
  # The builtins come before the C library: its headers are not there yet.
  set(BUILTINS_${target}_COMPILER_RT_BAREMETAL_BUILD ON CACHE BOOL "")

  list(APPEND RUNTIME_TARGETS "${target}")
  set(RUNTIMES_${target}_CMAKE_SYSTEM_NAME UnaOS CACHE STRING "")
  set(RUNTIMES_${target}_CMAKE_MODULE_PATH "${UNAOS_CMAKE_MODULES}" CACHE STRING "")
  set(RUNTIMES_${target}_CMAKE_BUILD_TYPE Release CACHE STRING "")
  set(RUNTIMES_${target}_CMAKE_TRY_COMPILE_TARGET_TYPE STATIC_LIBRARY CACHE STRING "")
  set(RUNTIMES_${target}_LLVM_ENABLE_RUNTIMES "compiler-rt;libc;libunwind;libcxxabi;libcxx" CACHE STRING "")
  set(RUNTIMES_${target}_RUNTIMES_USE_LIBC "llvm-libc" CACHE STRING "")
  set(RUNTIMES_${target}_LLVM_LIBC_FULL_BUILD ON CACHE BOOL "")
  set(RUNTIMES_${target}_LIBC_KERNEL_HEADERS "${UNAOS_KERNEL_HEADERS}" CACHE STRING "")
  # The C library's malloc is Scudo. Nothing else of compiler-rt is built here.
  set(RUNTIMES_${target}_LLVM_LIBC_INCLUDE_SCUDO ON CACHE BOOL "")
  set(RUNTIMES_${target}_COMPILER_RT_BUILD_SCUDO_STANDALONE_WITH_LLVM_LIBC ON CACHE BOOL "")
  set(RUNTIMES_${target}_COMPILER_RT_SCUDO_STANDALONE_BUILD_SHARED OFF CACHE BOOL "")
  set(RUNTIMES_${target}_COMPILER_RT_SANITIZERS_TO_BUILD scudo_standalone CACHE STRING "")
  set(RUNTIMES_${target}_COMPILER_RT_DEFAULT_TARGET_ONLY ON CACHE BOOL "")
  foreach(part BUILTINS GWP_ASAN XRAY LIBFUZZER PROFILE MEMPROF ORC CTX_PROFILE)
    set(RUNTIMES_${target}_COMPILER_RT_BUILD_${part} OFF CACHE BOOL "")
  endforeach()
  set(RUNTIMES_${target}_LIBUNWIND_ENABLE_SHARED OFF CACHE BOOL "")
  set(RUNTIMES_${target}_LIBUNWIND_USE_COMPILER_RT ON CACHE BOOL "")
  set(RUNTIMES_${target}_LIBCXXABI_ENABLE_SHARED OFF CACHE BOOL "")
  set(RUNTIMES_${target}_LIBCXXABI_USE_COMPILER_RT ON CACHE BOOL "")
  set(RUNTIMES_${target}_LIBCXXABI_USE_LLVM_UNWINDER ON CACHE BOOL "")
  set(RUNTIMES_${target}_LIBCXX_ENABLE_SHARED OFF CACHE BOOL "")
  set(RUNTIMES_${target}_LIBCXX_ENABLE_STATIC_ABI_LIBRARY ON CACHE BOOL "")
  set(RUNTIMES_${target}_LIBCXX_USE_COMPILER_RT ON CACHE BOOL "")
endforeach()

set(LLVM_BUILTIN_TARGETS "${BUILTIN_TARGETS}" CACHE STRING "")
set(LLVM_RUNTIME_TARGETS "${RUNTIME_TARGETS}" CACHE STRING "")
