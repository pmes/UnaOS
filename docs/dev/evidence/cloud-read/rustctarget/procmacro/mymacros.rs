extern crate proc_macro;
use proc_macro::{TokenStream, TokenTree};

/// make_answer!(name) gives fn name() -> u32 { 42 }
#[proc_macro]
pub fn make_answer(input: TokenStream) -> TokenStream {
    let Some(TokenTree::Ident(name)) = input.into_iter().next() else { panic!("a name is wanted") };
    format!("fn {name}() -> u32 {{ 42 }}").parse().unwrap()
}

/// A derive that counts the struct's braces' fields.
#[proc_macro_derive(Fields)]
pub fn fields(input: TokenStream) -> TokenStream {
    let mut name = None;
    let mut n = 0;
    let mut last_was_struct = false;
    for t in input {
        match t {
            TokenTree::Ident(i) if last_was_struct => { name = Some(i.to_string()); last_was_struct = false }
            TokenTree::Ident(i) => last_was_struct = i.to_string() == "struct",
            TokenTree::Group(g) => n = g.stream().into_iter()
                .filter(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == ':')).count(),
            _ => {}
        }
    }
    format!("impl {} {{ const FIELDS: usize = {n}; }}", name.unwrap()).parse().unwrap()
}

/// Panics on purpose.
#[proc_macro]
pub fn fails(_: TokenStream) -> TokenStream { panic!("this macro panics on purpose") }

/// An attribute that leaves the item as it is.
#[proc_macro_attribute]
pub fn same(_: TokenStream, item: TokenStream) -> TokenStream { item }
