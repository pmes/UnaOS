fn main() {
    println!("cargo::rustc-env=SCRIPT_SUM={}", (1..=10).sum::<u64>());
}
