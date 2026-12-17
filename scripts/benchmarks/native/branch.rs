fn main() {
    let mut x = 17i64;
    for i in 0..12_000_000 {
        if x % 4 < 2 {
            x = (x * 71 + i) % 1_000_003;
        } else {
            x = (x * 53 + i) % 1_000_033;
        }
    }
    println!("{x}");
}
