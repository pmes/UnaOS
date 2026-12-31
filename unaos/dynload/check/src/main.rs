//! A UnaOS program that loads two objects built for UnaOS: a plain one, to see that it is loaded
//! right, and a crate of procedural macros, whose macros it expands through the `proc_macro` bridge
//! just as `rustc` does (`rustc_metadata::host_dylib`, `rustc_expand::proc_macro`).
//!
//!     dynload-check <plain object> <macro object> <the macro object's symbol> [<refused object> ...]
#![allow(internal_features)]
#![feature(proc_macro_internals)]
extern crate proc_macro;

mod server;

use libloading::{Library, Symbol};
use proc_macro::bridge::client::Client;
use proc_macro::bridge::server as bridge;

struct Report {
    failed: u32,
}

impl Report {
    fn check(&mut self, what: &str, ok: bool) {
        println!("{} {what}", if ok { "PASS" } else { "FAIL" });
        self.failed += u32::from(!ok);
    }
}

fn plain(r: &mut Report, path: &str) {
    // SAFETY: the object is ../objects/demo_c.rs, and so are the types below.
    unsafe {
        let library = Library::new(path)
            .unwrap_or_else(|e| panic!("{e}: {:?}", std::error::Error::source(&e)));
        println!("{library:?}");
        let get = |name: &str| -> Symbol<'_, extern "C" fn() -> u32> { library.get(name).unwrap() };
        let answer: Symbol<'_, *const u32> = library.get("ANSWER").unwrap();
        r.check("a static variable", **answer == 42);
        r.check("the initialiser ran, once", get("started")() == 1);
        let name_len: Symbol<'_, extern "C" fn(usize) -> usize> = library.get("name_len").unwrap();
        r.check("relocated pointers", [name_len(0), name_len(1), name_len(2)] == [4, 3, 3]);
        let next = *get("next");
        r.check(
            "a thread variable has its initial value and keeps the next",
            [next(), next()] == [41, 42],
        );
        let grow: Symbol<'_, extern "C" fn() -> usize> = library.get("grow").unwrap();
        r.check("a thread variable on the object's own heap", [grow(), grow()] == [3, 5]);
        let others: Vec<_> = (0..4).map(|_| std::thread::spawn(move || [next(), next()])).collect();
        let others: Vec<_> = others.into_iter().map(|t| t.join().unwrap()).collect();
        r.check("other threads have their own", others == [[41, 42]; 4]);
        r.check("and this one still has its", next() == 43);
        r.check("a thread the object starts", get("in_a_thread")() == 41);
        let hold = *library.get::<extern "C" fn(bool) -> usize>("hold").unwrap();
        let destroyed = get("destroyed");
        let places: Vec<_> = (0..50)
            .map(|_| std::thread::spawn(move || [hold(false), hold(false)][0]).join().unwrap())
            .collect();
        r.check("destructors ran at the end of 50 threads", destroyed() == 100);
        let different: std::collections::BTreeSet<_> = places.iter().collect();
        println!(
            "the variable was at {} places: few if memory comes back and is used again",
            different.len()
        );
        library.get::<extern "C" fn()>("hold_in_a_thread").unwrap()();
        r.check("and of one that the object started", destroyed() == 101);
        hold(true);
        r.check("but not while this thread runs", destroyed() == 101);
        let again = Library::new(path).unwrap();
        let same = *again.get::<extern "C" fn() -> u32>("started").unwrap();
        r.check(
            "the same object is not loaded twice",
            same as usize == *get("started") as usize && same() == 1,
        );
        r.check("a missing symbol is an error", library.get::<extern "C" fn()>("nothing").is_err());
    }
}

fn macros(r: &mut Report, path: &str, symbol: &str) {
    // SAFETY: as in rustc_metadata::host_dylib.
    let macros = unsafe {
        let library = Library::new(path).unwrap();
        let symbol = library.get::<*const &[Client]>(symbol).unwrap().into_raw();
        std::mem::forget(library);
        **symbol
    };
    r.check("the list of macros", macros.len() == 3);
    let parse = |text| server::parse(text).unwrap();
    for (name, strategy) in [("same", bridge::SAME_THREAD), ("cross", bridge::CROSS_THREAD)] {
        let run1 = |i: usize, text| {
            macros[i].run1(&strategy, server::Compiler, parse(text), true).ok().map(|s| s.text())
        };
        let words = run1(0, "one two, (three) 4 five");
        println!("count_words! gives {words:?}");
        r.check(&format!("a function-like macro, {name} thread"), words.as_deref() == Some("3"));
        let named = [run1(1, "pub struct Thing { a: u8 }"), run1(1, "struct Other;")];
        println!("#[derive(Named)] gives {named:?}");
        // The macro counts in a thread variable. In a thread of its own each run begins at 1.
        let second = if name == "same" { 2 } else { 1 };
        let wanted = [("Thing", 1), ("Other", second)].map(|(n, i)| {
            Some(format!("impl {n} {{ pub const NAME : ( & str , usize ) = ( \"{n}\" , {i} ) ; }}"))
        });
        let close = |s: &Option<String>| s.as_ref().map(|s| s.replace(' ', ""));
        r.check(
            &format!("a derive macro, {name} thread"),
            named.each_ref().map(close) == wanted.each_ref().map(close),
        );
        let same =
            macros[2].run2(&strategy, server::Compiler, parse("x"), parse("fn f() {}"), true);
        let same = same.ok().map(|s| s.text());
        r.check(
            &format!("an attribute macro, {name} thread"),
            same == Some(parse("fn f() {}").text()),
        );
    }
}

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let mut r = Report { failed: 0 };
    plain(&mut r, &args[1]);
    macros(&mut r, &args[2], &args[3]);
    for path in &args[4..] {
        // SAFETY: nothing of it runs if it is refused, and it is a failure if it is not.
        let e = unsafe { Library::new(path.as_str()) }.err();
        let e = e.as_ref().and_then(std::error::Error::source).map(|e| e.to_string());
        println!("{path}: {e:?}");
        r.check("refused", e.is_some());
    }
    println!("{}", if r.failed == 0 { "ALL PASS" } else { "NOT AS EXPECTED" });
    // Coming back ends this thread as others end, with its destructors.
    std::process::ExitCode::from(r.failed as u8)
}
