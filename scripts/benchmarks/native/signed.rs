fn main() {
    let mut x = -17i64;
    let mut acc = 0i64;
    for i in 0..12_000_000 {
        x = (i - x * 73) % 1_000_003;
        acc += x % 256;
    }
    println!("{acc}");
}
