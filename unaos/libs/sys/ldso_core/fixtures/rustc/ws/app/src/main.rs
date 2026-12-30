fn main() {
    println!("cargo built this: sum={} macro={} script={}", part::sum(10), mac::sum_to!(10), env!("SCRIPT_SUM"));
}
