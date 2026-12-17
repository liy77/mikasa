fn main() {
    let mut x = 17i64;
    let mut acc = 0i64;
    for _ in 0..12_000_000 {
        if x > 1_048_576 {
            x -= 1_048_576;
        } else {
            x += 8191;
        }
        acc += x;
    }
    println!("{acc}");
}
