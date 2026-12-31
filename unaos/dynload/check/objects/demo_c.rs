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
