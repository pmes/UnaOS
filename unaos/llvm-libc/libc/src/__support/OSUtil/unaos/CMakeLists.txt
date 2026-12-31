if(NOT EXISTS ${CMAKE_CURRENT_SOURCE_DIR}/${LIBC_TARGET_ARCHITECTURE})
  return()
endif()

add_subdirectory(${LIBC_TARGET_ARCHITECTURE})

add_object_library(
  unaos_util
  SRCS
    exit.cpp
  HDRS
    io.h
    syscall.h
  DEPENDS
    .${LIBC_TARGET_ARCHITECTURE}.unaos_${LIBC_TARGET_ARCHITECTURE}_util
    libc.src.__support.common
    libc.src.__support.CPP.bit
    libc.src.__support.CPP.string_view
    libc.src.__support.error_or
    libc.include.sys_syscall
)

add_header_library(
  path
  HDRS
    path.h
  DEPENDS
    libc.src.__support.common
    libc.src.__support.CPP.string_view
)

add_subdirectory(syscall_wrappers)
