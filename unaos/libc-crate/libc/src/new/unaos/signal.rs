//! Header: `signal.h`

use crate::prelude::*;
use crate::{
    pid_t,
    uid_t,
};

pub type sig_atomic_t = c_int;
/// As in the rest of this crate, a number: `SIG_DFL`, `SIG_IGN`, or a function's address.
pub type sighandler_t = size_t;

s! {
    pub struct sigset_t {
        __signals: [c_ulong; 1],
    }

    pub struct stack_t {
        pub ss_sp: *mut c_void,
        pub ss_flags: c_int,
        pub ss_size: size_t,
    }

    pub struct sigaction {
        /// `sa_handler` or `sa_sigaction`: the two are one place.
        pub sa_sigaction: sighandler_t,
        pub sa_mask: sigset_t,
        pub sa_flags: c_int,
    }

    pub struct siginfo_t {
        pub si_signo: c_int,
        pub si_errno: c_int,
        pub si_code: c_int,
        /// What is here depends on the signal; the methods read it.
        __sifields: [u64; 16],
    }
}

s_no_extra_traits! {
    pub union sigval {
        pub sival_int: c_int,
        pub sival_ptr: *mut c_void,
    }
}

impl siginfo_t {
    /// Who sent the signal, for `kill` and `SIGCHLD`.
    pub unsafe fn si_pid(&self) -> pid_t {
        self.field(0)
    }

    /// The user who sent it, for `kill` and `SIGCHLD`.
    pub unsafe fn si_uid(&self) -> uid_t {
        self.field(4)
    }

    /// The child's exit code, for `SIGCHLD`.
    pub unsafe fn si_status(&self) -> c_int {
        self.field(8)
    }

    /// The value sent with a queued signal.
    pub unsafe fn si_value(&self) -> sigval {
        self.field(8)
    }

    /// The address that could not be used, for `SIGSEGV`, `SIGBUS`, `SIGILL` and `SIGFPE`.
    pub unsafe fn si_addr(&self) -> *mut c_void {
        self.field(0)
    }

    unsafe fn field<T: Copy>(&self, offset: usize) -> T {
        // SAFETY: the caller says which signal this is, and all offsets above are inside the field and aligned.
        unsafe {
            (&raw const self.__sifields)
                .byte_add(offset)
                .cast::<T>()
                .read()
        }
    }
}

pub const SIGHUP: c_int = 1;
pub const SIGINT: c_int = 2;
pub const SIGQUIT: c_int = 3;
pub const SIGILL: c_int = 4;
pub const SIGTRAP: c_int = 5;
pub const SIGABRT: c_int = 6;
pub const SIGIOT: c_int = 6;
pub const SIGBUS: c_int = 7;
pub const SIGFPE: c_int = 8;
pub const SIGKILL: c_int = 9;
pub const SIGUSR1: c_int = 10;
pub const SIGSEGV: c_int = 11;
pub const SIGUSR2: c_int = 12;
pub const SIGPIPE: c_int = 13;
pub const SIGALRM: c_int = 14;
pub const SIGTERM: c_int = 15;
pub const SIGSTKFLT: c_int = 16;
pub const SIGCHLD: c_int = 17;
pub const SIGCONT: c_int = 18;
pub const SIGSTOP: c_int = 19;
pub const SIGTSTP: c_int = 20;
pub const SIGTTIN: c_int = 21;
pub const SIGTTOU: c_int = 22;
pub const SIGURG: c_int = 23;
pub const SIGXCPU: c_int = 24;
pub const SIGXFSZ: c_int = 25;
pub const SIGVTALRM: c_int = 26;
pub const SIGPROF: c_int = 27;
pub const SIGWINCH: c_int = 28;
pub const SIGIO: c_int = 29;
pub const SIGPWR: c_int = 30;
pub const SIGSYS: c_int = 31;
pub const SIGPOLL: c_int = SIGIO;
pub const NSIG: c_int = 64;
pub const SIGRTMIN: c_int = 32;
pub const SIGRTMAX: c_int = NSIG;
pub const SIG_BLOCK: c_int = 0;
pub const SIG_UNBLOCK: c_int = 1;
pub const SIG_SETMASK: c_int = 2;
pub const SA_NOCLDSTOP: c_int = 0x00000001;
pub const SA_NOCLDWAIT: c_int = 0x00000002;
pub const SA_SIGINFO: c_int = 0x00000004;
pub const SA_RESTART: c_int = 0x10000000;
pub const SA_ONSTACK: c_int = 0x08000000;
pub const SA_NODEFER: c_int = 0x40000000;
pub const SS_ONSTACK: c_int = 0x1;
pub const SS_DISABLE: c_int = 0x2;
pub const SA_RESETHAND: c_int = 0x80000000u32 as c_int;
pub const MINSIGSTKSZ: size_t = 2048;
pub const SIGSTKSZ: size_t = 8192;
pub const SIG_DFL: sighandler_t = 0;
pub const SIG_IGN: sighandler_t = 1;
pub const SIG_ERR: sighandler_t = !0;

extern "C" {
    pub fn kill(pid: pid_t, sig: c_int) -> c_int;
    pub fn pthread_sigmask(how: c_int, set: *const sigset_t, oldset: *mut sigset_t) -> c_int;
    pub fn raise(signum: c_int) -> c_int;
    pub fn sigaction(signum: c_int, act: *const sigaction, oldact: *mut sigaction) -> c_int;
    pub fn sigaddset(set: *mut sigset_t, signum: c_int) -> c_int;
    pub fn sigaltstack(ss: *const stack_t, oss: *mut stack_t) -> c_int;
    pub fn sigdelset(set: *mut sigset_t, signum: c_int) -> c_int;
    pub fn sigemptyset(set: *mut sigset_t) -> c_int;
    pub fn sigfillset(set: *mut sigset_t) -> c_int;
    pub fn signal(signum: c_int, handler: sighandler_t) -> sighandler_t;
    pub fn sigprocmask(how: c_int, set: *const sigset_t, oldset: *mut sigset_t) -> c_int;
}
