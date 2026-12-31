//! Three procedural macros with state of their own, a thread variable and a heap.
extern crate proc_macro;
use proc_macro::{TokenStream, TokenTree};
use std::cell::RefCell;

thread_local!(static SEEN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) });

#[proc_macro]
pub fn count_words(input: TokenStream) -> TokenStream {
    let n = input.into_iter().filter(|t| matches!(t, TokenTree::Ident(_))).count();
    n.to_string().parse().unwrap()
}

#[proc_macro_derive(Named)]
pub fn named(input: TokenStream) -> TokenStream {
    let name = input.into_iter().skip_while(|t| t.to_string() != "struct").nth(1).unwrap().to_string();
    let before = SEEN.with(|s| { s.borrow_mut().push(name.clone()); s.borrow().len() });
    format!("impl {name} {{ pub const NAME: (&str, usize) = ({name:?}, {before}); }}").parse().unwrap()
}

#[proc_macro_attribute]
pub fn same(_: TokenStream, item: TokenStream) -> TokenStream { item }
