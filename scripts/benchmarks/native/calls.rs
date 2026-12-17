fn advance(x: i64, i: i64) -> i64 {
    (x * 31 + i) % 1_000_003
}
fn pair(x: i64, i: i64) -> i64 {
    advance(advance(x, i), i)
}
fn main() {
    let mut x = 17i64;
    for i in 0..12_000_000 {
        x = pair(x, i);
    }
    println!("{x}");
}
