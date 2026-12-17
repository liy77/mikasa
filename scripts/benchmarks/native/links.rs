fn main() {
    let mut links = Vec::new();
    for i in 0..65_536_i64 {
        links.push(i);
    }
    let mut seed = 12_345_i64;
    for i in (1..65_536).rev() {
        seed = (seed * 48_271) % 2_147_483_647;
        let j = seed % i;
        links.swap(i as usize, j as usize);
    }
    let mut cursor = 0_i64;
    let mut total = 0_i64;
    for _ in 0..4_000_000 {
        cursor = links[cursor as usize];
        total += cursor;
    }
    println!("{}", total + cursor);
}
