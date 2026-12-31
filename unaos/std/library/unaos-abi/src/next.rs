//! Calls that `std` is written for and that the kernel is still growing. An older kernel answers
//! `ENOSYS`.
//!
//! Every pointer is checked like any other call's (`EFAULT`). A size that does not fit is `EINVAL`.
//! Paths are absolute, as for `SYS_STAT`, and mean what they mean there. No call answers `EINTR`.

use crate::SpawnArg;

// ---- 83 to 89: handles, pipes, children ----
//
// A handle is a small number that belongs to the program: a file, a folder, one end of a pipe, the
// console, or nothing at all (`H_NULL`'s object). A program starts with exactly three: 0 its input,
// 1 its output, 2 its error output. All a program's handles are closed when it ends, however it
// ends.

/// `(*const SpawnReq, size)`: start a program. Its pid.
///
/// The child has the three handles of `stdio` as its 0, 1 and 2, and no other. They are duplicates:
/// the caller still has, and must close, its own. The child belongs to the caller: `SYS_WAIT_PID`
/// and `SYS_KILL` work on it whatever its handles are. All that concerns the child is in place
/// before it runs.
///
/// `ENOENT`, `EACCES`: the file. `ENOEXEC`: not a program, or one the loader refuses. `EBADF`: a
/// handle. `E2BIG`: words and variables too long. `ENOTDIR`, `ENOENT`: `cwd` is no folder.
/// `EAGAIN`: no room for one more program now.
pub const SYS_SPAWN_REQ: u64 = 83;
/// `(*mut [u64; 2])`: make a pipe. Writes its read handle, then its write handle.
///
/// Reading waits for at least one byte; 0 is the end, which comes when the pipe is empty and every
/// duplicate of the write handle is closed. Writing waits for room and never drops a byte; `EPIPE`
/// once every duplicate of the read handle is closed. Any bytes, not only text.
pub const SYS_PIPE: u64 = 84;
/// `(handle, *mut u8, len, offset)`: read at most `len` bytes. How many; 0 at the end.
///
/// With `OFF_POS` at the handle's position, which moves with it in one step. With another offset at
/// that place, and the position stays. A pipe and the console take only `OFF_POS` (`ESPIPE`). The
/// console gives what is typed as UTF-8 and ends at Ctrl-D. `EBADF`: not a handle, or not open for
/// reading. `EISDIR`: a folder.
pub const SYS_HREAD: u64 = 85;
/// `(handle, *const u8, len, offset)`: write at most `len` bytes. How many, at least 1.
///
/// Offsets as for `SYS_HREAD`; a handle opened with `O_APPEND` writes at the end of the file, found
/// and written in one step, whatever the offset is. What lies between the old end and the new bytes
/// reads as zeros. The console takes any bytes and shows what is not UTF-8 as it likes.
pub const SYS_HWRITE: u64 = 86;
pub const OFF_POS: u64 = u64::MAX;
/// `(handle)`: close it. The number is free again whatever the answer is.
pub const SYS_HCLOSE: u64 = 87;
/// `(handle)`: a second handle for the same open object, with the same position.
pub const SYS_HDUP: u64 = 88;
/// `(*mut PollItem, count, timeout in nanoseconds or NO_TIMEOUT)`: wait until one of them is ready.
/// How many are; 0 is the timeout.
pub const SYS_POLL: u64 = 89;
pub const NO_TIMEOUT: u64 = u64::MAX;

/// In `SpawnReq::stdio`: reads end at once, writes are taken and thrown away.
pub const H_NULL: u64 = u64::MAX;

/// What `SYS_SPAWN_REQ` reads.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct SpawnReq {
    pub path: SpawnArg,
    /// `args_len` `SpawnArg`s, the program's name first.
    pub args: u64,
    pub args_len: u64,
    /// `env_len` `SpawnArg`s, each `NAME=value`: all the child gets.
    pub env: u64,
    pub env_len: u64,
    /// The child's working folder. Empty for the user's home, or none without a login.
    pub cwd: SpawnArg,
    pub stdio: [u64; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct PollItem {
    pub handle: u64,
    pub want: u32,
    /// Written by the kernel. `POLL_END` is there without being asked for.
    pub ready: u32,
}
pub const POLL_READ: u32 = 1;
pub const POLL_WRITE: u32 = 2;
/// The other end is closed: reading gives what is left and then 0.
pub const POLL_END: u32 = 4;

// ---- 90 to 99: threads and memory ----

/// `(address)`: set the calling thread's FS base. The kernel keeps it across every switch and
/// never reads what it points to.
pub const SYS_SET_TP: u64 = 90;
/// `(entry, stack top, argument, thread pointer)`: start a thread in this program. Its id.
///
/// It begins at `entry` with `rsp` the stack top (a multiple of 16), `rdi` the argument, FS base the
/// thread pointer and all else zero, on any core. `EAGAIN`: no room for one more thread now.
pub const SYS_THREAD_START: u64 = 91;
/// `(word, map address, map length)`: end the calling thread. Does not come back.
///
/// In this order: unmap the memory, if the length is not 0 (it is the stack this thread is on);
/// store 1 in the `u32` at `word` and wake all who wait there, if `word` is not 0. After the store
/// the kernel touches nothing of the thread's. This is all there is to joining.
pub const SYS_THREAD_END: u64 = 92;
/// `(code)`: end the whole program, every thread of it. What `SYS_WAIT_PID` then tells is `code`. A
/// fault in any thread, and `SYS_KILL`, also end the whole program.
pub const SYS_EXIT_ALL: u64 = 93;
/// `(*const u32, expected, timeout in nanoseconds or NO_TIMEOUT)`: sleep if the word is
/// `expected`; look and sleep are one step against `SYS_FUTEX_WAKE`.
///
/// 0: woken, perhaps for no reason. `EAGAIN`: the word was different. `ETIMEDOUT`: at least that
/// long has passed. Never an answer that means "too many are waiting".
pub const SYS_FUTEX_WAIT: u64 = 94;
/// `(*const u32, count)`: wake at most `count` that sleep there. How many. An address that is no
/// longer mapped is 0, not an error: the last owner may have freed it.
pub const SYS_FUTEX_WAKE: u64 = 95;
/// `(0, length, protection)`: new memory, all zeros, at an address the kernel chooses. The address.
/// Lengths and addresses are multiples of `PAGE`. Memory is found when it is first touched.
/// `ENOMEM`: not even the addresses, or more than the system would ever have.
pub const SYS_MAP: u64 = 96;
/// `(address, length)`: give back any part of what `SYS_MAP` gave.
pub const SYS_UNMAP: u64 = 97;
/// `(address, length, protection)`. An access that is not allowed is a fault.
pub const SYS_PROTECT: u64 = 98;
/// `(what)`: one of the numbers below.
pub const SYS_QUERY_NUM: u64 = 99;

pub const PAGE: usize = 4096;
pub const PROT_NONE: u64 = 0;
pub const PROT_READ: u64 = 1;
pub const PROT_WRITE: u64 = 2;
pub const PROT_EXEC: u64 = 4;

/// The number of threads of this program that can run at one time.
pub const NUM_CPUS: u64 = 0;
/// Nanoseconds since boot. Never less than any thread was told before.
pub const NUM_CLOCK_NS: u64 = 1;
/// The program's pid, the same in each of its threads.
pub const NUM_PID: u64 = 2;

// ---- 100 to 110: files ----

/// `(path, path length, O_ flags)`: open a file, or with `O_READ` alone a folder, for `SYS_HLIST`
/// and `SYS_HSTAT`. A handle, at position 0.
///
/// A handle is the object, not its name: after a rename it is the same file. A file that is
/// unlinked or replaced while open either lives until its last handle is closed, or the unlink is
/// `EBUSY`; a handle never comes to mean another file. `O_CREATE` and `O_CREATE_NEW` look and
/// create in one step. `ENOENT`, `EEXIST`, `EACCES`, `EISDIR` (a folder for writing), `ENOTDIR`,
/// `EMFILE` (too many handles).
pub const SYS_HOPEN: u64 = 100;
pub const O_READ: u64 = 1;
pub const O_WRITE: u64 = 2;
/// With `O_WRITE`: each write goes to the end.
pub const O_APPEND: u64 = 4;
/// Make the file if it is not there.
pub const O_CREATE: u64 = 8;
/// Make the file; `EEXIST` if there is anything of that name.
pub const O_CREATE_NEW: u64 = 16;
/// Empty the file.
pub const O_TRUNC: u64 = 32;
/// `(handle, offset, SEEK_)`: the new position. `EINVAL` before 0; past the end is allowed.
/// `ESPIPE`: a pipe or the console.
pub const SYS_HSEEK: u64 = 101;
pub const SEEK_START: u64 = 0;
pub const SEEK_CURRENT: u64 = 1;
pub const SEEK_END: u64 = 2;
/// `(handle, *mut UserStat)`: as `SYS_STAT`, of the open object. `kind` may also be one of these.
pub const SYS_HSTAT: u64 = 102;
pub const KIND_FILE: u32 = 0;
pub const KIND_FOLDER: u32 = 1;
pub const KIND_PIPE: u32 = 2;
pub const KIND_CONSOLE: u32 = 3;
pub const KIND_NULL: u32 = 4;
/// `(handle, length)`: cut the file, or lengthen it with zeros. The position stays.
pub const SYS_HSETLEN: u64 = 103;
/// `(handle)`: come back when the file's bytes and its size are on the disk.
pub const SYS_HSYNC: u64 = 104;
/// `(folder handle, *mut u8, len)`: the next names, as whole `ListEntry` records. The bytes
/// written; 0 at the end.
///
/// The handle keeps the place. A name that is there from the first call to the last is given
/// exactly once; one that comes or goes meanwhile, once or not at all. No `.` or `..`. `EINVAL`:
/// `len` is too short for the next record (`LIST_MIN` never is).
pub const SYS_HLIST: u64 = 105;
/// `(path, length)`: make a folder. `EEXIST` if there is anything of that name, `ENOENT` if its
/// parent is not there.
pub const SYS_MKDIR: u64 = 106;
/// `(path, length)`: remove an empty folder. `ENOTEMPTY`, `ENOTDIR`.
pub const SYS_RMDIR: u64 = 107;
/// `(path, length)`: remove a file. `EISDIR`.
pub const SYS_REMOVE: u64 = 108;
/// `(from, length, to, length)`: rename a file or folder on one volume, in one step. A file `to`
/// is replaced, and so is an empty folder by a folder; at no time is there no `to`. The same name
/// twice is a success that does nothing. `EISDIR`, `ENOTDIR`, `ENOTEMPTY`, `EXDEV` (two volumes).
pub const SYS_RENAME_OVER: u64 = 109;
/// `(START_, *mut u8, len)`: what the program was started with. The whole length, of which at most
/// `len` bytes are written.
pub const SYS_START_INFO: u64 = 110;
/// Each `NAME=value`, ended by a zero byte.
pub const START_ENV: u64 = 0;
/// `SpawnReq::cwd`, or the home folder. `ENOENT` if there is none.
pub const START_CWD: u64 = 1;
/// The program's own path.
pub const START_EXE: u64 = 2;

/// What precedes each name of `SYS_HLIST`. The next record is `size` bytes after this one.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ListEntry {
    pub id: u64,
    /// This header, the name and up to 7 bytes, so that it is a multiple of 8.
    pub size: u16,
    pub name_len: u16,
    /// As in `UserStat`.
    pub kind: u32,
}
pub const LIST_MIN: usize = 1024;

// Errors that no older call gives.
pub const EXDEV: i64 = -18;
pub const EMFILE: i64 = -24;
pub const ESPIPE: i64 = -29;
pub const ENAMETOOLONG: i64 = -36;
pub const ENOTEMPTY: i64 = -39;
pub const ETIMEDOUT: i64 = -110;
