# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# Does a configured build have the values that were asked for? CMake keeps what is in a cache, so a build folder that is
# used again can go on with an old value and say nothing. This compares each value and stops at a difference.
#
#   cd <build> && cmake <the same -D...> -DPART=<part> [-DFILE=<file>] -P readback.cmake
#
#   PART=top                 the folder's own cache: every -D, and every value of FILE, a cache file as for cmake -C
#   PART=BUILTINS, RUNTIMES  the caches of the builds inside it, one for each target: each value that FILE calls
#                            <PART>_<target>_<name>. They are there once `ninja <part>-<target>-configure` ran.
#
# A folder also has what CMake found out about the compiler. The kernel's headers in that must be those asked for too.
cmake_minimum_required(VERSION 3.20)

get_cmake_property(names CACHE_VARIABLES)
list(REMOVE_ITEM names PART FILE)
if(FILE)
  include("${FILE}")
  get_cmake_property(after CACHE_VARIABLES)
  list(REMOVE_ITEM after PART FILE ${names})
  list(APPEND names ${after})
endif()

set(compared 0)
set(wrong "")
function(compare name asked folder)
  if(NOT EXISTS "${folder}/CMakeCache.txt")
    message(FATAL_ERROR "readback: ${folder} is not configured")
  endif()
  # A cache has a line for each value: <name>:<type>=<value>.
  string(REGEX REPLACE "([.+])" "\\\\\\1" pattern "${name}")
  file(STRINGS "${folder}/CMakeCache.txt" line REGEX "^${pattern}:[A-Z]+=")
  string(FIND "${line}" "=" at)
  math(EXPR at "${at} + 1")
  string(SUBSTRING "${line}" ${at} -1 has)
  string(REPLACE "\\;" ";" has "${has}") # file(STRINGS) marks each one of a list.
  if(line STREQUAL "" OR NOT has STREQUAL asked)
    if(line STREQUAL "")
      set(has "(no such value)")
    endif()
    set(wrong "${wrong}\n  ${name}, in ${folder}\n    asked: ${asked}\n    has:   ${has}" PARENT_SCOPE)
  endif()
  math(EXPR compared "${compared} + 1")
  set(compared ${compared} PARENT_SCOPE)
endfunction()

# Where the compiler of |folder| looks for headers, without its own folders and this machine's.
function(compare_include_folders folder)
  file(GLOB files "${folder}/CMakeFiles/*/CMakeCCompiler.cmake" "${folder}/CMakeFiles/*/CMakeCXXCompiler.cmake")
  if(files STREQUAL "")
    message(FATAL_ERROR "readback: ${folder} has no file about its compiler")
  endif()
  foreach(file IN LISTS files)
    set(CMAKE_C_IMPLICIT_INCLUDE_DIRECTORIES "")
    set(CMAKE_CXX_IMPLICIT_INCLUDE_DIRECTORIES "")
    include("${file}")
    set(has ${CMAKE_C_IMPLICIT_INCLUDE_DIRECTORIES} ${CMAKE_CXX_IMPLICIT_INCLUDE_DIRECTORIES})
    list(FILTER has EXCLUDE REGEX "^/usr/|/lib/clang/[0-9]+/include$")
    list(FILTER has EXCLUDE REGEX "^${CMAKE_BINARY_DIR}/")
    if(NOT has STREQUAL UNAOS_KERNEL_HEADERS)
      set(wrong "${wrong}\n  the folders with headers, in ${file}\n    asked: ${UNAOS_KERNEL_HEADERS}\n    has:   ${has}")
    endif()
    math(EXPR compared "${compared} + 1")
  endforeach()
  set(wrong "${wrong}" PARENT_SCOPE)
  set(compared ${compared} PARENT_SCOPE)
endfunction()

set(folders "")
foreach(name IN LISTS names)
  # CMake gives the paths of its own programs in script mode too; nobody asked for them.
  if(name MATCHES "^CMAKE_(COMMAND|CPACK_COMMAND|CTEST_COMMAND|ROOT)$")
    continue()
  endif()
  if(PART STREQUAL top)
    compare(${name} "${${name}}" "${CMAKE_BINARY_DIR}")
  elseif(name MATCHES "^${PART}_([^_]+_?[0-9]*-[a-z]+-[a-z]+)_(.+)$")
    set(target ${CMAKE_MATCH_1})
    set(inner ${CMAKE_MATCH_2})
    string(TOLOWER ${PART} part)
    set(folder "${CMAKE_BINARY_DIR}/runtimes/${part}-${target}-bins")
    compare(${inner} "${${name}}" "${folder}")
    if(PART STREQUAL RUNTIMES)
      list(APPEND folders "${folder}")
    endif()
  endif()
endforeach()
list(REMOVE_DUPLICATES folders)
foreach(folder IN LISTS folders)
  compare_include_folders("${folder}")
endforeach()
if(compared EQUAL 0)
  message(FATAL_ERROR "readback: nothing was compared")
endif()
if(NOT wrong STREQUAL "")
  message(FATAL_ERROR "readback: ${PART}: this build folder does not have what this run asks for:${wrong}")
endif()
message(STATUS "readback: ${PART}: ${compared} values are what this run asks for")
