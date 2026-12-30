use proc_macro::TokenStream;

#[proc_macro]
pub fn sum_to(n: TokenStream) -> TokenStream {
    let n: u64 = n.to_string().parse().unwrap();
    format!("{}u64", (1..=n).sum::<u64>()).parse().unwrap()
}
