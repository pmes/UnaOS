//! What the loader can be asked about without a compiler around it.
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU32, Ordering};
static STARTED: AtomicU32 = AtomicU32::new(0);
static NAMES: [&str; 3] = ["zero", "one", "two"];
thread_local!(static N: Cell<u32> = const { Cell::new(40) });
thread_local!(static TEXT: RefCell<String> = RefCell::new(String::from("t")));
#[used] #[unsafe(link_section = ".init_array")] static FIRST: extern "C" fn() = { extern "C" fn f() { STARTED.fetch_add(1, Ordering::Relaxed); } f };
#[unsafe(no_mangle)] pub extern "C" fn started() -> u32 { STARTED.load(Ordering::Relaxed) }
#[unsafe(no_mangle)] pub extern "C" fn next() -> u32 { N.with(|n| { n.set(n.get() + 1); n.get() }) }
#[unsafe(no_mangle)] pub extern "C" fn grow() -> usize { TEXT.with(|t| { t.borrow_mut().push_str("xy"); t.borrow().len() }) }
#[unsafe(no_mangle)] pub extern "C" fn name_len(i: usize) -> usize { NAMES[i].len() }
#[unsafe(no_mangle)] pub static ANSWER: u32 = 42;
#[unsafe(no_mangle)] pub extern "C" fn in_a_thread() -> u32 { std::thread::spawn(|| { println!("a thread of the object's own std"); next() }).join().unwrap() }

/// Counts those that a thread's end has destroyed. It holds a string of the object's own heap.
struct Held(String);
static DESTROYED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
impl Drop for Held {
    fn drop(&mut self) {
        // Another thread variable, perhaps new: it can still be used here.
        TEXT.with(|t| t.borrow_mut().push_str(&self.0));
        DESTROYED.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if self.0 == "say" { println!("a destructor of the object, at the end of a thread") }
    }
}
thread_local!(static HELD: RefCell<Vec<Held>> = const { RefCell::new(Vec::new()) });
/// Makes one, and gives the address of this thread's variable.
#[unsafe(no_mangle)] pub extern "C" fn hold(say: bool) -> usize {
    HELD.with(|h| { h.borrow_mut().push(Held(if say { "say" } else { "" }.into())); h.as_ptr().addr() })
}
#[unsafe(no_mangle)] pub extern "C" fn destroyed() -> u32 { DESTROYED.load(std::sync::atomic::Ordering::SeqCst) }
/// A thread of the object's own std ends with one.
#[unsafe(no_mangle)] pub extern "C" fn hold_in_a_thread() { std::thread::spawn(|| { hold(false); }).join().unwrap() }
