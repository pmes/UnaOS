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

add_header_library(
  net_address
  HDRS
    net_address.h
  DEPENDS
    libc.hdr.errno_macros
    libc.hdr.sys_socket_macros
    libc.hdr.types.size_t
    libc.hdr.types.socklen_t
    libc.hdr.types.struct_sockaddr
    libc.hdr.types.struct_sockaddr_in
    libc.hdr.types.struct_sockaddr_in6
    libc.include.sys_syscall
    libc.src.__support.common
    libc.src.__support.error_or
    libc.src.__support.macros.config
    libc.src.string.memory_utils.inline_memcpy
)

add_header_library(
  net_io
  HDRS
    net_io.h
  DEPENDS
    libc.hdr.errno_macros
    libc.hdr.stdint_proxy
    libc.hdr.sys_socket_macros
    libc.hdr.types.size_t
    libc.hdr.types.ssize_t
    libc.include.sys_syscall
    libc.src.__support.OSUtil.osutil
    libc.src.__support.common
    libc.src.__support.error_or
    libc.src.__support.macros.config
)

add_header_library(
  joined_buffer
  HDRS
    joined_buffer.h
  DEPENDS
    libc.hdr.errno_macros
    libc.hdr.types.size_t
    libc.hdr.types.struct_iovec
    libc.src.__support.CPP.new
    libc.src.__support.alloc_checker
    libc.src.__support.common
    libc.src.__support.error_or
    libc.src.__support.macros.config
    libc.src.string.memory_utils.inline_memcpy
)

add_subdirectory(syscall_wrappers)
