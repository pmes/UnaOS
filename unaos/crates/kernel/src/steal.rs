//! CHARTER: Kernel — how long this machine's cores stood still because a host gave their time to others (HOSTSTEAL, LEDGER SR11059).
//!
//! A guest's core is a thread of the host. While it waits for a real core nothing here runs, but every clock goes on, so a timed test reads
//! red for nothing. KVM counts that wait for each core and writes it into a page the guest names (`MSR_KVM_STEAL_TIME`). On a machine that
//! is no guest, or whose host does not count, the figure is `-`, never 0: a 0 would say that somebody looked.
//!
//! This is a measure. It changes no verdict.
use core::fmt;
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};

#[cfg(target_arch = "x86_64")]
const CORES: usize = crate::arch::gdt::MAX_CPUS;
#[cfg(not(target_arch = "x86_64"))]
const CORES: usize = 1;

#[cfg(target_arch = "x86_64")]
mod kvm {
    use super::CORES;
    use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::{Acquire, Relaxed, Release}, fence};

    /// The host's record for one core: 64 bytes, on a 64-byte line of its own (Linux `struct kvm_steal_time`).
    #[repr(C, align(64))]
    struct Record {
        ns: AtomicU64,
        /// Odd while the host is writing.
        version: AtomicU32,
        rest: [AtomicU32; 13],
    }
    static RECORDS: [Record; CORES] = [const { Record { ns: AtomicU64::new(0), version: AtomicU32::new(0), rest: [const { AtomicU32::new(0) }; 13] } }; CORES];
    static ON: [AtomicBool; CORES] = [const { AtomicBool::new(false) }; CORES];

    const MSR_KVM_STEAL_TIME: u32 = 0x4b56_4d03;
    const FEATURE_STEAL_TIME: u32 = 1 << 5;

    fn offered() -> bool {
        use core::arch::x86_64::__cpuid;
        if __cpuid(1).ecx & 1 << 31 == 0 {
            return false; // no hypervisor
        }
        // KVM's own leaves are at 0x40000000, or 0x100 higher when it also speaks another host's language.
        [0x4000_0000u32, 0x4000_0100].into_iter().any(|base| {
            let id = __cpuid(base);
            [id.ebx, id.ecx, id.edx] == [0x4b4d_564b, 0x564b_4d56, 0x0000_004d] && __cpuid(base + 1).eax & FEATURE_STEAL_TIME != 0
        })
    }

    /// This core, once, by itself: give the host the address of its record.
    pub fn arm(cpu: usize) {
        if cpu >= CORES || !offered() {
            return;
        }
        let Some(pa) = crate::arch::memory::translate(&raw const RECORDS[cpu] as u64) else { return };
        // SAFETY: the CPUID bit read above says this MSR exists. The value is the physical address of a static, 64-byte aligned record that
        // nothing else uses and that is never freed; every field is an atomic, so the host's writes are no data race for us.
        unsafe { x86_64::registers::model_specific::Msr::new(MSR_KVM_STEAL_TIME).write(pa | 1) };
        ON[cpu].store(true, Release);
    }

    /// Nanoseconds taken from `cpu` since it was armed.
    pub fn ns(cpu: usize) -> Option<u64> {
        if !ON.get(cpu)?.load(Acquire) {
            return None;
        }
        let r = &RECORDS[cpu];
        for _ in 0..64 {
            let v = r.version.load(Acquire);
            let ns = r.ns.load(Relaxed);
            fence(Acquire);
            if v & 1 == 0 && r.version.load(Relaxed) == v {
                return Some(ns);
            }
            core::hint::spin_loop();
        }
        None
    }
}

/// This core tells the host where to count. Once, when the core comes up.
#[cfg(target_arch = "x86_64")]
pub fn arm(cpu: usize) {
    kvm::arm(cpu);
}

/// What was taken from `cpu` since it came up; `None` = nobody counts.
pub fn ns(cpu: usize) -> Option<u64> {
    #[cfg(target_arch = "x86_64")]
    return kvm::ns(cpu);
    #[cfg(not(target_arch = "x86_64"))]
    {
        let _ = cpu;
        None
    }
}

/// What each core had lost at one moment.
#[derive(Clone, Copy)]
pub struct Mark([Option<u64>; CORES], u64);

pub fn mark() -> Mark {
    Mark(core::array::from_fn(ns), crate::arch::ms())
}

/// What was lost in a window: `<worst core's ms>@c<n>/<all cores' ms>`, or `-` when no host counts.
#[derive(Clone, Copy, Default)]
pub struct Lost {
    pub worst_ms: u64,
    pub worst_cpu: usize,
    pub all_ms: u64,
    pub cores: usize,
    pub window_ms: u64,
}

impl Mark {
    pub fn lost(&self) -> Lost {
        let mut l = Lost { window_ms: crate::arch::ms().saturating_sub(self.1), ..Lost::default() };
        let (mut worst, mut all) = (0, 0);
        for (cpu, was) in self.0.iter().enumerate() {
            let (Some(was), Some(is)) = (was, ns(cpu)) else { continue };
            let d = is.saturating_sub(*was);
            l.cores += 1;
            all += d;
            if d > worst {
                (worst, l.worst_cpu) = (d, cpu);
            }
        }
        (l.worst_ms, l.all_ms) = (worst / 1_000_000, all / 1_000_000);
        l
    }
}

impl fmt::Display for Lost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.cores == 0 {
            return f.write_str("-");
        }
        write!(f, "{}@c{}/{}", self.worst_ms, self.worst_cpu, self.all_ms)
    }
}

/// One running window for a reader that asks again and again: what was lost since it last asked.
pub struct Window([AtomicU64; CORES], AtomicU64);

impl Window {
    pub const fn new() -> Self {
        Window([const { AtomicU64::new(u64::MAX) }; CORES], AtomicU64::new(0))
    }

    /// Since the last call; the first call answers `-`.
    pub fn take(&self) -> Lost {
        let was = Mark(core::array::from_fn(|c| Some(self.0[c].load(Relaxed)).filter(|&v| v != u64::MAX)), self.1.load(Relaxed));
        let l = was.lost();
        for (c, w) in self.0.iter().enumerate() {
            if let Some(v) = ns(c) {
                w.store(v, Relaxed);
            }
        }
        self.1.store(crate::arch::ms(), Relaxed);
        l
    }
}

/// Milliseconds taken from the calling core between two of its own readings; `-` = nobody counts.
pub struct Here(pub Option<u64>);
impl fmt::Display for Here {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(ns) => write!(f, "{}", ns / 1_000_000),
            None => f.write_str("-"),
        }
    }
}

/// The calling core's count (for a task that stays on its core).
pub fn here_ns() -> Option<u64> {
    ns(crate::arch::sched::meter_current_cpu())
}

/// `[steal] …`: once when the cores are up, whether a host counts here.
#[cfg(target_arch = "x86_64")]
pub fn say_armed() {
    let cores = mark().0.iter().flatten().count();
    serial_println!("[steal] host={} cores={} (HOSTSTEAL SR11059: time a host took from this machine's cores; `-` = nobody counts)", if cores > 0 { "kvm" } else { "-" }, cores);
}

/// After a test: what the host took while it ran, when that is 5 ms or more on one core.
pub fn say_test(name: &str, m: &Mark) {
    let l = m.lost();
    if l.worst_ms >= 5 {
        serial_println!("[steal] test={} window_ms={} steal_ms={} pct={}", name, l.window_ms, l, l.worst_ms * 100 / l.window_ms.max(1));
    }
}
