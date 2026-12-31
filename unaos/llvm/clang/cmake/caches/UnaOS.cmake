# This file sets up a CMakeCache for a toolchain that builds programs for UnaOS:
# clang and lld for the host, and for each UnaOS target compiler-rt's builtins,
# LLVM's C library, libunwind, libc++abi and libc++, all of them static.
#
#   cmake -G Ninja -S llvm -B <build> \
#     -DUNAOS_KERNEL_HEADERS=<the folder that has unaos/syscall.h> \
#     -DUNAOS_CMAKE_MODULES=<the folder that has Platform/UnaOS.cmake> \
#     -C clang/cmake/caches/UnaOS.cmake
#
# CMake reads its arguments in order, so the two folders are before -C. CMake
# itself does not know UnaOS, so it needs the second one. In a program
# with Rust in it, Rust's unwinder is the only one: such a program does not link
# libunwind.

set(UNAOS_TARGETS "x86_64-unknown-unaos;aarch64-unknown-unaos" CACHE STRING "")
set(UNAOS_KERNEL_HEADERS "" CACHE PATH "")
set(UNAOS_CMAKE_MODULES "" CACHE PATH "")

if(NOT EXISTS "${UNAOS_KERNEL_HEADERS}/unaos/syscall.h")
  message(FATAL_ERROR "No unaos/syscall.h in UNAOS_KERNEL_HEADERS, which is \"${UNAOS_KERNEL_HEADERS}\". It must be before -C.")
endif()
if(NOT EXISTS "${UNAOS_CMAKE_MODULES}/Platform/UnaOS.cmake")
  message(FATAL_ERROR "No Platform/UnaOS.cmake in UNAOS_CMAKE_MODULES, which is \"${UNAOS_CMAKE_MODULES}\". It must be before -C.")
endif()

set(CMAKE_BUILD_TYPE Release CACHE STRING "")
set(LLVM_TARGETS_TO_BUILD "AArch64;X86" CACHE STRING "")
set(LLVM_ENABLE_PROJECTS "clang;lld" CACHE STRING "")
set(LLVM_ENABLE_PER_TARGET_RUNTIME_DIR ON CACHE BOOL "")
set(LLVM_INCLUDE_TESTS OFF CACHE BOOL "")
set(LLVM_INCLUDE_EXAMPLES OFF CACHE BOOL "")
set(LLVM_INCLUDE_BENCHMARKS OFF CACHE BOOL "")
set(LLVM_INCLUDE_DOCS OFF CACHE BOOL "")
foreach(library ZLIB ZSTD LIBXML2 LIBEDIT)
  set(LLVM_ENABLE_${library} OFF CACHE STRING "")
endforeach()

foreach(target ${UNAOS_TARGETS})
  list(APPEND BUILTIN_TARGETS "${target}")
  set(BUILTINS_${target}_CMAKE_SYSTEM_NAME Generic CACHE STRING "")
  set(BUILTINS_${target}_CMAKE_BUILD_TYPE Release CACHE STRING "")
  set(BUILTINS_${target}_CMAKE_TRY_COMPILE_TARGET_TYPE STATIC_LIBRARY CACHE STRING "")
  # The LLVM of this build, never one that is installed on the machine.
  set(BUILTINS_${target}_LLVM_DIR "${CMAKE_BINARY_DIR}/lib/cmake/llvm" CACHE PATH "")
  # The builtins come before the C library: its headers are not there yet.
  set(BUILTINS_${target}_COMPILER_RT_BAREMETAL_BUILD ON CACHE BOOL "")
  # It reads the processor's registers, which the kernel does not let a program
  # do.
  set(BUILTINS_${target}_COMPILER_RT_DISABLE_AARCH64_FMV ON CACHE BOOL "")

  list(APPEND RUNTIME_TARGETS "${target}")
  set(RUNTIMES_${target}_CMAKE_SYSTEM_NAME UnaOS CACHE STRING "")
  set(RUNTIMES_${target}_CMAKE_MODULE_PATH "${UNAOS_CMAKE_MODULES}" CACHE STRING "")
  set(RUNTIMES_${target}_CMAKE_BUILD_TYPE Release CACHE STRING "")
  set(RUNTIMES_${target}_CMAKE_TRY_COMPILE_TARGET_TYPE STATIC_LIBRARY CACHE STRING "")
  set(RUNTIMES_${target}_LLVM_ENABLE_RUNTIMES "compiler-rt;libc;libunwind;libcxxabi;libcxx" CACHE STRING "")
  set(RUNTIMES_${target}_RUNTIMES_USE_LIBC "llvm-libc" CACHE STRING "")
  set(RUNTIMES_${target}_LLVM_LIBC_FULL_BUILD ON CACHE BOOL "")
  set(RUNTIMES_${target}_LIBC_KERNEL_HEADERS "${UNAOS_KERNEL_HEADERS}" CACHE STRING "")
  set(RUNTIMES_${target}_CMAKE_C_FLAGS "-idirafter ${UNAOS_KERNEL_HEADERS}" CACHE STRING "")
  set(RUNTIMES_${target}_CMAKE_CXX_FLAGS "-idirafter ${UNAOS_KERNEL_HEADERS}" CACHE STRING "")
  # The C library's malloc is Scudo. Nothing else of compiler-rt is built here.
  set(RUNTIMES_${target}_LLVM_LIBC_INCLUDE_SCUDO ON CACHE BOOL "")
  set(RUNTIMES_${target}_COMPILER_RT_BUILD_SCUDO_STANDALONE_WITH_LLVM_LIBC ON CACHE BOOL "")
  set(RUNTIMES_${target}_COMPILER_RT_SCUDO_STANDALONE_BUILD_SHARED OFF CACHE BOOL "")
  set(RUNTIMES_${target}_COMPILER_RT_SANITIZERS_TO_BUILD scudo_standalone CACHE STRING "")
  set(RUNTIMES_${target}_COMPILER_RT_DEFAULT_TARGET_ONLY ON CACHE BOOL "")
  foreach(part BUILTINS GWP_ASAN XRAY LIBFUZZER PROFILE MEMPROF ORC CTX_PROFILE)
    set(RUNTIMES_${target}_COMPILER_RT_BUILD_${part} OFF CACHE BOOL "")
  endforeach()
  # A check for a library only makes an archive here, so it finds every library.
  # What it would have found:
  foreach(library
      LIBCXX_HAS_PTHREAD_LIB LIBCXX_HAS_RT_LIB LIBCXX_HAS_ATOMIC_LIB
      LIBCXX_HAS_GCC_LIB LIBCXX_HAS_GCC_S_LIB
      LIBCXXABI_HAS_PTHREAD_LIB LIBCXXABI_HAS_DL_LIB
      LIBCXXABI_HAS_GCC_LIB LIBCXXABI_HAS_GCC_S_LIB
      LIBUNWIND_HAS_PTHREAD_LIB LIBUNWIND_HAS_DL_LIB
      LIBUNWIND_HAS_GCC_LIB LIBUNWIND_HAS_GCC_S_LIB
      COMPILER_RT_HAS_GCC_LIB COMPILER_RT_HAS_GCC_S_LIB
      COMPILER_RT_HAS_LIBATOMIC COMPILER_RT_HAS_LIBDL COMPILER_RT_HAS_LIBRT
      COMPILER_RT_HAS_LIBPTHREAD COMPILER_RT_HAS_LIBEXECINFO
      COMPILER_RT_HAS_LIBCXX COMPILER_RT_HAS_LIBSTDCXX
      COMPILER_RT_HAS_LIBUNWIND)
    set(RUNTIMES_${target}_${library} OFF CACHE BOOL "")
  endforeach()
  foreach(library
      LIBCXXABI_HAS_C_LIB LIBCXXABI_HAS_CXA_THREAD_ATEXIT_IMPL
      LIBUNWIND_HAS_C_LIB COMPILER_RT_HAS_LIBC COMPILER_RT_HAS_LIBM)
    set(RUNTIMES_${target}_${library} ON CACHE BOOL "")
  endforeach()
  set(RUNTIMES_${target}_LIBUNWIND_ENABLE_SHARED OFF CACHE BOOL "")
  set(RUNTIMES_${target}_LIBUNWIND_USE_COMPILER_RT ON CACHE BOOL "")
  set(RUNTIMES_${target}_LIBCXXABI_ENABLE_SHARED OFF CACHE BOOL "")
  set(RUNTIMES_${target}_LIBCXXABI_USE_COMPILER_RT ON CACHE BOOL "")
  set(RUNTIMES_${target}_LIBCXXABI_USE_LLVM_UNWINDER ON CACHE BOOL "")
  set(RUNTIMES_${target}_LIBCXXABI_ENABLE_STATIC_UNWINDER OFF CACHE BOOL "")
  set(RUNTIMES_${target}_LIBCXX_ENABLE_SHARED OFF CACHE BOOL "")
  set(RUNTIMES_${target}_LIBCXX_CXX_ABI libcxxabi CACHE STRING "")
  # The driver links libc++ alone, so libc++abi is in it.
  set(RUNTIMES_${target}_LIBCXX_ENABLE_STATIC_ABI_LIBRARY ON CACHE BOOL "")
  # The C library has neither openat() and its kind nor a time zone database.
  set(RUNTIMES_${target}_LIBCXX_ENABLE_FILESYSTEM OFF CACHE BOOL "")
  set(RUNTIMES_${target}_LIBCXX_ENABLE_TIME_ZONE_DATABASE OFF CACHE BOOL "")
  set(RUNTIMES_${target}_LIBCXX_INCLUDE_BENCHMARKS OFF CACHE BOOL "")
  set(RUNTIMES_${target}_LIBCXX_USE_COMPILER_RT ON CACHE BOOL "")
endforeach()

set(LLVM_BUILTIN_TARGETS "${BUILTIN_TARGETS}" CACHE STRING "")
set(LLVM_RUNTIME_TARGETS "${RUNTIME_TARGETS}" CACHE STRING "")
