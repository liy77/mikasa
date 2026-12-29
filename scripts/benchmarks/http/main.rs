// Rust emitted for client.mika by the former Precise translator at aff7a2b1.
use ::mikasa_http:: { HttpRequest }  ;

fn main() {
    let url = std::env::args().nth(1).unwrap();
    let mut request = HttpRequest::get(&url);
    if url.starts_with("https://") {
        let version = std::env::args().nth(2).unwrap().parse::<i64>().unwrap();
        assert_eq!(request.protocol(version), 0);
        let ca = std::fs::read("ca.der").unwrap();
        assert_eq!(request.add_root(&ca), 0)
    }
    let mut total = 0u64;
    for _ in 0..1101 {
        let answer = request.send();
        assert_eq!(answer.status(), 200);
        total += answer.body_length()
    }
    println!("{}", total)
}
