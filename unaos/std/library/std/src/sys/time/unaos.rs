//! UnaOS: `Instant` is the time since boot; `SystemTime` is the kernel's clock (UTC).
use unaos_abi::{self as abi, EAGAIN, ENOSYS, QUERY_BOOT_NS, WALL_NOT_SET, WallTime};

use crate::sys::pal::ticks_ms;
use crate::time::Duration;

#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub struct Instant(Duration);

/// `Instant`s count from this long before boot, so that one from before boot can be computed.
const BEFORE_BOOT: Duration = Duration::from_secs(1 << 40);

/// Time since 1970. UnaOS has no earlier times.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub struct SystemTime(Duration);

pub const UNIX_EPOCH: SystemTime = SystemTime(Duration::ZERO);

impl Instant {
    pub fn now() -> Instant {
        let since_boot = match abi::query_num(QUERY_BOOT_NS) {
            ENOSYS => Duration::from_millis(ticks_ms()),
            ns => Duration::from_nanos(ns as u64),
        };
        Instant(BEFORE_BOOT + since_boot)
    }

    pub fn checked_sub_instant(&self, other: &Instant) -> Option<Duration> {
        self.0.checked_sub(other.0)
    }

    pub fn checked_add_duration(&self, other: &Duration) -> Option<Instant> {
        Some(Instant(self.0.checked_add(*other)?))
    }

    pub fn checked_sub_duration(&self, other: &Duration) -> Option<Instant> {
        Some(Instant(self.0.checked_sub(*other)?))
    }
}

impl SystemTime {
    pub const MAX: SystemTime = SystemTime(Duration::MAX);
    pub const MIN: SystemTime = SystemTime(Duration::ZERO);

    pub fn now() -> SystemTime {
        SystemTime::wall_clock().0
    }

    /// The time, and whether the machine's clock was set since it started. Before that the
    /// kernel counts from 1970 at the start.
    pub fn wall_clock() -> (SystemTime, bool) {
        let mut t = WallTime::default();
        match abi::wall_time(&mut t) {
            0 => (SystemTime::from_unix(t.secs, t.nanos), t.flags & WALL_NOT_SET == 0),
            // This arm GOES when every kernel has call 147: the older call has whole seconds, and
            // none while the clock is not set.
            ENOSYS => match abi::time() {
                EAGAIN => (SystemTime(Instant::now().0 - BEFORE_BOOT), false),
                r if r < 0 => panic!("the kernel did not give the time: {r}"),
                secs => (SystemTime::from_unix(secs as u64, 0), true),
            },
            r => panic!("the kernel did not give the time: {r}"),
        }
    }

    pub fn from_unix(secs: u64, ns: u32) -> SystemTime {
        SystemTime(Duration::new(secs, ns))
    }

    pub fn to_unix(self) -> (u64, u32) {
        (self.0.as_secs(), self.0.subsec_nanos())
    }

    pub fn sub_time(&self, other: &SystemTime) -> Result<Duration, Duration> {
        self.0.checked_sub(other.0).ok_or_else(|| other.0 - self.0)
    }

    pub fn checked_add_duration(&self, other: &Duration) -> Option<SystemTime> {
        Some(SystemTime(self.0.checked_add(*other)?))
    }

    pub fn checked_sub_duration(&self, other: &Duration) -> Option<SystemTime> {
        Some(SystemTime(self.0.checked_sub(*other)?))
    }
}
