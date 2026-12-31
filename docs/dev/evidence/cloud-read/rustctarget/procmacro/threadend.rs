// A macro whose object has a thread variable with a destructor; rustc's own thread, which expanded it, then ends.
extern crate proc_macro;
use proc_macro::TokenStream;
struct Said(&'static str);
impl Drop for Said {
    fn drop(&mut self) { eprintln!("dropped at the thread's end: {}", self.0) }
}
thread_local!(static V: Said = Said("the macro's variable"));
#[proc_macro]
pub fn touch(_: TokenStream) -> TokenStream { V.with(|v| assert!(!v.0.is_empty())); TokenStream::new() }
