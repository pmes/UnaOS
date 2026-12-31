// Threads that wait for a parking_lot lock that is held for a second, then for a condition with a time limit; and a
// command line over std's limit, for its kind of error.
use parking_lot::{Condvar, Mutex, RwLock};
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};

fn main() {
    let m = Arc::new(Mutex::new(0u64));
    let held = m.lock();
    let start = Arc::new(Barrier::new(5));
    let threads: Vec<_> = (0..4)
        .map(|_| {
            let (m, start) = (m.clone(), start.clone());
            std::thread::spawn(move || {
                start.wait();
                *m.lock() += 1;
            })
        })
        .collect();
    start.wait();
    std::thread::sleep(Duration::from_secs(1));
    drop(held);
    for t in threads {
        t.join().unwrap();
    }
    assert_eq!(*m.lock(), 4);
    println!("mutex held for 1 s against 4 threads: all got it");

    let c = Condvar::new();
    let t = Instant::now();
    let r = c.wait_for(&mut m.lock(), Duration::from_millis(300));
    assert!(r.timed_out() && t.elapsed() >= Duration::from_millis(300));
    println!("condition with a limit of 300 ms: over after {} ms", t.elapsed().as_millis());

    let rw = Arc::new(RwLock::new(0u64));
    let n: Vec<_> = (0..4)
        .map(|_| {
            let rw = rw.clone();
            std::thread::spawn(move || {
                for _ in 0..20_000 {
                    *rw.write() += 1;
                    std::hint::black_box(*rw.read());
                }
            })
        })
        .collect();
    for t in n {
        t.join().unwrap();
    }
    assert_eq!(*rw.read(), 80_000);
    println!("reader-writer lock: 80000 of 80000");

    let e = std::process::Command::new("/nothing").arg("x".repeat(3 << 20)).spawn().unwrap_err();
    println!("3 MiB of arguments: {:?}", e.kind());
}
