//! Header: `stdio.h`

use crate::off_t;
use crate::prelude::*;

/// Only the C library knows what is in it.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FILE {
    _private: [u8; 0],
}

s_no_extra_traits! {
    pub struct cookie_io_functions_t {
        pub read: Option<
            unsafe extern "C" fn(cookie: *mut c_void, buf: *mut c_char, size: size_t) -> ssize_t,
        >,
        pub write: Option<
            unsafe extern "C" fn(cookie: *mut c_void, buf: *const c_char, size: size_t) -> ssize_t,
        >,
        pub seek: Option<
            unsafe extern "C" fn(cookie: *mut c_void, offset: *mut off_t, whence: c_int) -> c_int,
        >,
        pub close: Option<unsafe extern "C" fn(cookie: *mut c_void) -> c_int>,
    }
}

pub const EOF: c_int = -1;
pub const _IONBF: c_int = 2;
pub const _IOLBF: c_int = 1;
pub const _IOFBF: c_int = 0;
pub const BUFSIZ: c_uint = 1024;
pub const FILENAME_MAX: c_uint = 4096;

extern "C" {
    pub static mut stdin: *mut FILE;
    pub static mut stdout: *mut FILE;
    pub static mut stderr: *mut FILE;

    pub fn asprintf(buffer: *mut *mut c_char, format: *const c_char, ...) -> c_int;
    pub fn clearerr(stream: *mut FILE);
    pub fn clearerr_unlocked(stream: *mut FILE);
    pub fn fclose(file: *mut FILE) -> c_int;
    pub fn fdopen(fd: c_int, mode: *const c_char) -> *mut FILE;
    pub fn feof(stream: *mut FILE) -> c_int;
    pub fn feof_unlocked(stream: *mut FILE) -> c_int;
    pub fn ferror(stream: *mut FILE) -> c_int;
    pub fn ferror_unlocked(stream: *mut FILE) -> c_int;
    pub fn fflush(file: *mut FILE) -> c_int;
    pub fn fgetc(stream: *mut FILE) -> c_int;
    pub fn fgetc_unlocked(stream: *mut FILE) -> c_int;
    pub fn fgets(buf: *mut c_char, n: c_int, stream: *mut FILE) -> *mut c_char;
    pub fn fileno(stream: *mut FILE) -> c_int;
    pub fn flockfile(stream: *mut FILE);
    pub fn fopen(filename: *const c_char, mode: *const c_char) -> *mut FILE;
    pub fn fopencookie(
        cookie: *mut c_void,
        mode: *const c_char,
        ops: cookie_io_functions_t,
    ) -> *mut FILE;
    pub fn fprintf(stream: *mut FILE, format: *const c_char, ...) -> c_int;
    pub fn fputc(c: c_int, stream: *mut FILE) -> c_int;
    pub fn fputs(s: *const c_char, stream: *mut FILE) -> c_int;
    pub fn fread(ptr: *mut c_void, size: size_t, nobj: size_t, stream: *mut FILE) -> size_t;
    pub fn fread_unlocked(
        buf: *mut c_void,
        size: size_t,
        nobj: size_t,
        stream: *mut FILE,
    ) -> size_t;
    pub fn fscanf(stream: *mut FILE, format: *const c_char, ...) -> c_int;
    pub fn fseek(stream: *mut FILE, offset: c_long, whence: c_int) -> c_int;
    pub fn fseeko(stream: *mut FILE, offset: off_t, whence: c_int) -> c_int;
    pub fn ftell(stream: *mut FILE) -> c_long;
    pub fn ftello(stream: *mut FILE) -> off_t;
    pub fn funlockfile(stream: *mut FILE);
    pub fn fwrite(ptr: *const c_void, size: size_t, nobj: size_t, stream: *mut FILE) -> size_t;
    pub fn fwrite_unlocked(
        buf: *const c_void,
        size: size_t,
        nobj: size_t,
        stream: *mut FILE,
    ) -> size_t;
    pub fn getc(stream: *mut FILE) -> c_int;
    pub fn getc_unlocked(stream: *mut FILE) -> c_int;
    pub fn getchar() -> c_int;
    pub fn getchar_unlocked() -> c_int;
    pub fn perror(s: *const c_char);
    pub fn printf(format: *const c_char, ...) -> c_int;
    pub fn putc(c: c_int, stream: *mut FILE) -> c_int;
    pub fn putchar(c: c_int) -> c_int;
    pub fn puts(s: *const c_char) -> c_int;
    pub fn remove(filename: *const c_char) -> c_int;
    pub fn rename(oldname: *const c_char, newname: *const c_char) -> c_int;
    pub fn renameat(
        olddirfd: c_int,
        oldpath: *const c_char,
        newdirfd: c_int,
        newpath: *const c_char,
    ) -> c_int;
    pub fn rewind(stream: *mut FILE);
    pub fn scanf(format: *const c_char, ...) -> c_int;
    pub fn setbuf(stream: *mut FILE, buf: *mut c_char);
    pub fn setvbuf(stream: *mut FILE, buffer: *mut c_char, mode: c_int, size: size_t) -> c_int;
    pub fn snprintf(s: *mut c_char, n: size_t, format: *const c_char, ...) -> c_int;
    pub fn sprintf(s: *mut c_char, format: *const c_char, ...) -> c_int;
    pub fn sscanf(s: *const c_char, format: *const c_char, ...) -> c_int;
    pub fn ungetc(c: c_int, stream: *mut FILE) -> c_int;
}
