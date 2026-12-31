//! UnaOS: `Instant` is the kernel's tick count (milliseconds since boot); `SystemTime` is its clock
//! (UTC, seconds).
use unaos_abi::{EAGAIN, SYS_TIME};

use crate::sys::pal::{call, ticks_ms};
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
        Instant(BEFORE_BOOT + Duration::from_millis(ticks_ms()))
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

    /// std gives this no way to fail, so a machine whose clock was never set is a panic that says
    /// so, not 1970.
    pub fn now() -> SystemTime {
        // SAFETY: no pointers.
        match unsafe { call(SYS_TIME, 0, 0, 0, 0) } {
            EAGAIN => panic!("the machine's clock has not been set since it started"),
            r if r < 0 => panic!("the kernel did not give the time: {r}"),
            secs => SystemTime::from_unix(secs as u64),
        }
    }

    pub fn from_unix(secs: u64) -> SystemTime {
        SystemTime(Duration::from_secs(secs))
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
