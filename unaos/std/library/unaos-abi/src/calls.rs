//! The calls themselves, each a function that puts its arguments where the kernel wants them.
//!
//! Every answer is the kernel's: zero or more, or an error of this crate. A kernel that does not
//! have a call yet answers `ENOSYS`. Paths are UTF-8; one that does not begin with `/` begins in
//! the current folder. Times are in nanoseconds, with `FUTEX_FOREVER` for none. A handle names a
//! file, a folder, one end of a pipe or the console; a program starts with 0 its input, 1 its
//! output and 2 its error output.

use crate::*;

/// One UnaOS call.
///
/// The kernel zeroes rdi, rsi, rdx, r8, r9 and r10 on every return and `syscall` itself takes rcx
/// and r11, so all of them are declared lost.
///
/// # Safety
/// Pointer arguments are valid for what the call does with them.
#[cfg(target_arch = "x86_64")]
#[inline]
unsafe fn call(n: u64, a0: u64, a1: u64, a2: u64, a3: u64) -> i64 {
    let r: i64;
    // SAFETY: the caller answers for the pointers; the clobbers are the kernel's whole contract.
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") n => r,
            inlateout("rdi") a0 => _,
            inlateout("rsi") a1 => _,
            inlateout("rdx") a2 => _,
            inlateout("r10") a3 => _,
            lateout("rcx") _, lateout("r11") _, lateout("r8") _, lateout("r9") _,
            options(nostack),
        )
    };
    r
}

fn path_call(n: u64, path: &str) -> i64 {
    // SAFETY: `path` is readable for its length.
    unsafe { call(n, path.as_ptr() as u64, path.len() as u64, 0, 0) }
}

// ---- children and pipes ----

/// Start a program. Its pid. It has duplicates of the three handles of `stdio` as its 0, 1 and 2
/// and no others, and all that concerns it is in place before it runs.
///
/// # Safety
/// What `req` points to is readable.
pub unsafe fn spawn(req: &SpawnReq) -> i64 {
    // SAFETY: the caller answers for what is in it.
    unsafe { call(SYS_SPAWN_REQ, req as *const _ as u64, size_of::<SpawnReq>() as u64, 0, 0) }
}

/// How a child ended, into `out`. With `WAIT_NOHANG`, `EAGAIN` while it runs.
pub fn wait_pid(pid: u64, out: &mut WaitStatus, flags: u64) -> i64 {
    // SAFETY: `out` is a writable WaitStatus.
    unsafe { call(SYS_WAIT_PID, pid, out as *mut _ as u64, flags, 0) }
}

/// Stop a child. Its pid is nobody else's until `wait_pid` has collected it.
pub fn kill(pid: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call(SYS_KILL, pid, 0, 0, 0) }
}

/// A handle on which the kernel says that this program was asked to stop (Ctrl-C): one record to
/// read for each time, and `poll` waits for it. A program that never made one is ended instead.
pub fn stop_handle() -> i64 {
    // SAFETY: no pointers.
    unsafe { call(SYS_STOP_HANDLE, 0, 0, 0, 0) }
}

/// Make a pipe: its read handle, then its write handle, into `out`. Reading waits for a byte, and
/// ends when every duplicate of the write handle is closed. Writing waits for room, and is `EPIPE`
/// when every duplicate of the read handle is closed.
pub fn pipe(out: &mut [u64; 2]) -> i64 {
    // SAFETY: `out` is writable.
    unsafe { call(SYS_PIPE, out.as_mut_ptr() as u64, 0, 0, 0) }
}

/// Wait until one of `items` is ready. How many are; 0 is the timeout.
pub fn poll(items: &mut [PollItem], timeout: u64) -> i64 {
    // SAFETY: `items` is writable.
    unsafe { call(SYS_POLL, items.as_mut_ptr() as u64, items.len() as u64, timeout, 0) }
}

/// What the program was started with (`START_`). The whole length, of which `out` gets what it
/// holds.
pub fn start_info(what: u64, out: &mut [u8]) -> i64 {
    // SAFETY: `out` is writable for its length.
    unsafe { call(SYS_START_INFO, what, out.as_mut_ptr() as u64, out.len() as u64, 0) }
}

/// The older way to write to the console: text only.
pub fn write_console(text: &[u8]) -> i64 {
    // SAFETY: `text` is readable for its length.
    unsafe { call(SYS_WRITE, 1, text.as_ptr() as u64, text.len() as u64, 0) }
}

// ---- time, chance, the user ----

pub fn sleep_ms(ms: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call(SYS_SLEEP_MS, ms, 0, 0, 0) }
}

/// Seconds since 1970. `EAGAIN` if the machine's clock was not set.
pub fn time() -> i64 {
    // SAFETY: no pointers.
    unsafe { call(SYS_TIME, 0, 0, 0, 0) }
}

pub fn get_info(out: &mut UserInfo) -> i64 {
    // SAFETY: `out` is a writable UserInfo.
    unsafe { call(SYS_GETINFO, out as *mut _ as u64, 0, 0, 0) }
}

/// Random bytes, at most `GETRANDOM_MAX`. How many.
pub fn get_random(out: &mut [u8]) -> i64 {
    // SAFETY: `out` is writable for its length.
    unsafe { call(SYS_GETRANDOM, out.as_mut_ptr() as u64, out.len() as u64, 0, 0) }
}

/// The user's record (`WHOAMI_HDR_LEN`). `ENOENT` without a login.
pub fn who_am_i(out: &mut [u8]) -> i64 {
    // SAFETY: `out` is writable for its length.
    unsafe { call(SYS_WHOAMI, out.as_mut_ptr() as u64, out.len() as u64, 0, 0) }
}

// ---- threads and memory ----

/// Set the calling thread's thread pointer (FS base).
///
/// # Safety
/// Code of this program that uses thread-local data finds it there.
pub unsafe fn set_thread_pointer(tp: u64) -> i64 {
    // SAFETY: the caller's.
    unsafe { call(SYS_THREAD_PTR, THREAD_PTR_SET, tp, 0, 0) }
}

/// Start a thread. A handle for `thread_join` or `thread_detach`.
///
/// # Safety
/// `start` describes memory that is the thread's alone.
pub unsafe fn thread_start(start: &ThreadStart) -> i64 {
    let len = size_of::<ThreadStart>() as u64;
    // SAFETY: the caller's.
    unsafe { call(SYS_THREAD_START, start as *const _ as u64, len, 0, 0) }
}

/// Wait until the thread has ended and its memory is unmapped.
pub fn thread_join(thread: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call(SYS_THREAD_JOIN, thread, 0, 0, 0) }
}

/// Give the handle up: the thread goes on, and nobody will join it.
pub fn thread_detach(thread: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call(SYS_THREAD_DETACH, thread, 0, 0, 0) }
}

/// End the calling thread. Comes back only as an error.
pub fn thread_exit() -> i64 {
    // SAFETY: no pointers.
    unsafe { call(SYS_THREAD_EXIT, 0, 0, 0, 0) }
}

/// End the program, every thread of it. Comes back only as an error.
pub fn exit(code: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call(SYS_EXIT, code, 0, 0, 0) }
}

/// Sleep if the word is `expected`. 0 when woken, perhaps for no reason; `EAGAIN` if the word was
/// different; `ETIMEDOUT`.
///
/// # Safety
/// `word` is mapped for the length of the call.
pub unsafe fn futex_wait(word: *const u32, expected: u32, timeout: u64) -> i64 {
    // SAFETY: the caller's.
    unsafe { call(SYS_FUTEX_WAIT_FOR, word as u64, expected as u64, timeout, 0) }
}

/// Wake at most `count` that sleep at `word`. How many. The word is not touched, and may be gone.
pub fn futex_wake(word: *const u32, count: u64) -> i64 {
    // SAFETY: the kernel only looks for sleepers by this address.
    unsafe { call(SYS_FUTEX, word as u64, FUTEX_WAKE, count, 0) }
}

pub fn yield_now() -> i64 {
    // SAFETY: no pointers.
    unsafe { call(SYS_YIELD, 0, 0, 0, 0) }
}

/// Lengthen the program's old heap, which only grows. Where it ended before.
pub fn grow_heap(len: usize) -> i64 {
    // SAFETY: new memory touches none the program already has.
    unsafe { call(SYS_SBRK, len as u64, 0, 0, 0) }
}

/// New zeroed memory of whole pages, where the kernel likes. Its address.
pub fn map(len: usize, prot: u64) -> i64 {
    // SAFETY: new memory touches none the program already has.
    unsafe { call(SYS_MAP, 0, len as u64, prot, 0) }
}

/// Give back whole pages that `map` gave: any of them, and across the border of two maps that lie
/// side by side.
///
/// # Safety
/// Nothing uses them any more.
pub unsafe fn unmap(at: usize, len: usize) -> i64 {
    // SAFETY: the caller's.
    unsafe { call(SYS_UNMAP, at as u64, len as u64, 0, 0) }
}

/// Change what may be done with whole pages that `map` gave.
///
/// # Safety
/// Nothing uses them in a way that is no longer allowed.
pub unsafe fn protect(at: usize, len: usize, prot: u64) -> i64 {
    // SAFETY: the caller's.
    unsafe { call(SYS_PROTECT, at as u64, len as u64, prot, 0) }
}

/// Memory with a file's bytes from `offset`, a multiple of `PAGE`. After the file's end they are
/// zeros to the end of the page, and `EINVAL` beyond. With `PROT_WRITE` the changes are this
/// program's alone. Its address; `unmap` and `protect` are for it too, and it outlives the handle.
pub fn map_file(handle: u64, offset: u64, len: usize, prot: u64) -> i64 {
    // SAFETY: new memory touches none the program already has.
    unsafe { call(SYS_MAP_FILE, handle, offset, len as u64, prot) }
}

/// One number the kernel knows (`QUERY_`).
pub fn query_num(what: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call(SYS_QUERY_NUM, what, 0, 0, 0) }
}

// ---- handles ----

/// Open a file (`FILE_O_`), or with `FILE_O_READ` alone a folder. A handle at position 0, which
/// stays with the object whatever becomes of its name.
pub fn open(path: &str, flags: u64) -> i64 {
    // SAFETY: `path` is readable for its length.
    unsafe { call(SYS_FILE_OPEN, path.as_ptr() as u64, path.len() as u64, flags, 0) }
}

/// Read at `offset`, or with `FILE_AT_POS` where the handle is, which then moves. How many bytes;
/// 0 is the end.
///
/// # Safety
/// `buf` is writable for `len`.
pub unsafe fn read(handle: u64, buf: *mut u8, len: usize, offset: u64) -> i64 {
    // SAFETY: the caller's.
    unsafe { call(SYS_FILE_READ, handle, buf as u64, len as u64, offset) }
}

/// Write, as `read` reads. Any bytes, to the console too. How many bytes, at least one. A handle
/// opened with `FILE_O_APPEND` writes at the end whatever the offset is.
pub fn write(handle: u64, buf: &[u8], offset: u64) -> i64 {
    // SAFETY: `buf` is readable for its length.
    unsafe { call(SYS_FILE_WRITE, handle, buf.as_ptr() as u64, buf.len() as u64, offset) }
}

/// Move the position (`FILE_SEEK_`). The new one.
pub fn seek(handle: u64, offset: i64, from: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call(SYS_FILE_SEEK, handle, offset as u64, from, 0) }
}

pub fn stat(handle: u64, out: &mut FileStat) -> i64 {
    // SAFETY: `out` is a writable FileStat.
    unsafe { call(SYS_FILE_STAT, handle, out as *mut _ as u64, size_of::<FileStat>() as u64, 0) }
}

pub fn path_stat(path: &str, out: &mut FileStat) -> i64 {
    // SAFETY: `path` is readable for its length and `out` is a writable FileStat.
    unsafe {
        call(
            SYS_PATH_STAT,
            path.as_ptr() as u64,
            path.len() as u64,
            out as *mut _ as u64,
            size_of::<FileStat>() as u64,
        )
    }
}

/// Cut the file, or lengthen it with zeros. The position stays.
pub fn set_len(handle: u64, len: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call(SYS_FILE_SET_LEN, handle, len, 0, 0) }
}

/// Come back when the file's bytes and size are on the disk. 1 if this kind of disk does not say
/// so, and all that is known is that it has them.
pub fn sync(handle: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call(SYS_FILE_SYNC, handle, 0, 0, 0) }
}

pub fn close(handle: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call(SYS_FILE_CLOSE, handle, 0, 0, 0) }
}

/// A second handle for the same open object, with the same position.
pub fn dup(handle: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call(SYS_FILE_DUP, handle, FILE_DUP_ANY, 0, 0) }
}

/// The next names of a folder, as whole `ListEntry` records. The bytes written; 0 is the end.
pub fn list(handle: u64, out: &mut [u8]) -> i64 {
    // SAFETY: `out` is writable for its length.
    unsafe { call(SYS_FILE_LIST, handle, out.as_mut_ptr() as u64, out.len() as u64, 0) }
}

pub fn make_folder(path: &str) -> i64 {
    path_call(SYS_FOLDER_MAKE, path)
}

/// Remove an empty folder.
pub fn remove_folder(path: &str) -> i64 {
    path_call(SYS_FOLDER_REMOVE, path)
}

/// Remove a file.
pub fn remove(path: &str) -> i64 {
    path_call(SYS_PATH_REMOVE, path)
}

/// The program's current folder, for all its threads. The whole length, of which `out` gets what it
/// holds.
pub fn cwd(out: &mut [u8]) -> i64 {
    // SAFETY: `out` is writable for its length.
    unsafe { call(SYS_FOLDER_GET, out.as_mut_ptr() as u64, out.len() as u64, 0, 0) }
}

pub fn set_cwd(path: &str) -> i64 {
    path_call(SYS_FOLDER_SET, path)
}

/// Rename, in one step. A file `to` is replaced, and so is an empty folder by a folder. A name
/// renamed to itself stays.
pub fn rename(from: &str, to: &str) -> i64 {
    let (f, t) = (from.as_bytes(), to.as_bytes());
    // SAFETY: both are readable for their lengths.
    unsafe {
        call(SYS_PATH_RENAME, f.as_ptr() as u64, f.len() as u64, t.as_ptr() as u64, t.len() as u64)
    }
}
