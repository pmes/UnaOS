# SPDX-License-Identifier: MIT OR Apache-2.0
#
# What CMake has to know about UnaOS until CMake knows it itself: pass this folder's parent in CMAKE_MODULE_PATH.
# UNIX means for CMake that paths and tools are as on Unix. There are no shared libraries yet.
set(UNIX 1)
set(CMAKE_EXECUTABLE_SUFFIX ".ELF")
set_property(GLOBAL PROPERTY TARGET_SUPPORTS_SHARED_LIBS FALSE)
