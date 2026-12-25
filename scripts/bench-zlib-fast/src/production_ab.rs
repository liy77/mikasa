use std::{hint::black_box, path::Path, time::Instant};

// These four files are copied from the two actual revisions by production_ab.py.
// Only the service's crate path is adjusted to keep the revisions isolated.
#[path="old_codec.rs"] mod old_codec;
#[path="old_service.rs"] mod old_service;
#[path="new_codec.rs"] mod new_codec;
#[path="new_service.rs"] mod new_service;

fn emit(corpus:&str, operation:&str, level:i32, bytes:usize, implementation:&str, times:Vec<u128>) {
    let values=times.iter().map(u128::to_string).collect::<Vec<_>>().join(",");
    println!("{corpus}\t{operation}\t{level}\t{implementation}\t{bytes}\t{values}");
}

fn main() {
    let args=std::env::args().collect::<Vec<_>>();
    let data=Path::new(&args[1]);
    let runs:usize=args[2].parse().unwrap();
    assert!(runs>=5);
    for corpus in ["repetition","json-lines","random","mixed"] {
        let input=std::fs::read(data.join(format!("{corpus}.raw"))).unwrap();
        let reference=std::fs::read(data.join(format!("{corpus}.zlib"))).unwrap();
        for level in [1,9,12] {
            let old_expected=old_service::compress(&input,level,true).unwrap();
            let mut fresh=Vec::new();
            let n=new_service::compress_fast_into(&input,level,true,usize::MAX,&mut fresh).unwrap();
            let new_expected=fresh[..n].to_vec();
            assert_eq!(old_codec::decompress(&old_expected,input.len(),true).unwrap(),input);
            assert_eq!(old_codec::decompress(&new_expected,input.len(),true).unwrap(),input);
            assert_eq!(new_codec::decompress(&old_expected,input.len(),true).unwrap(),input);
            assert_eq!(new_codec::decompress(&new_expected,input.len(),true).unwrap(),input);
            let mut scratch=Vec::new();
            let(mut old,mut new)=(Vec::new(),Vec::new());
            for round in 0..runs+3 {
                for offset in 0..2 {
                    if (round+offset)%2==0 {
                        let start=Instant::now();
                        let got=black_box(old_service::compress(black_box(&input),level,true).unwrap());
                        let elapsed=start.elapsed().as_nanos();
                        assert_eq!(got,old_expected);
                        if round>=3 { old.push(elapsed); }
                    } else {
                        let start=Instant::now();
                        let len=black_box(new_service::compress_fast_into(black_box(&input),level,true,usize::MAX,&mut scratch).unwrap());
                        let elapsed=start.elapsed().as_nanos();
                        assert_eq!(&scratch[..len],new_expected);
                        if round>=3 { new.push(elapsed); }
                    }
                }
            }
            emit(corpus,"encode",level,old_expected.len(),"baseline",old);
            emit(corpus,"encode",level,new_expected.len(),"candidate",new);
        }
        let(mut old,mut new)=(Vec::new(),Vec::new());
        let mut scratch=Vec::new();
        for round in 0..runs+3 {
            for offset in 0..2 {
                if (round+offset)%2==0 {
                    let start=Instant::now();
                    let got=black_box(old_codec::decompress(black_box(&reference),input.len(),true).unwrap());
                    let elapsed=start.elapsed().as_nanos();
                    assert_eq!(got,input);
                    if round>=3 { old.push(elapsed); }
                } else {
                    let start=Instant::now();
                    let len=black_box(new_codec::decompress_into(black_box(&reference),input.len(),true,&mut scratch).unwrap());
                    let elapsed=start.elapsed().as_nanos();
                    assert_eq!(&scratch[..len],input);
                    if round>=3 { new.push(elapsed); }
                }
            }
        }
        emit(corpus,"decode",1,input.len(),"baseline",old);
        emit(corpus,"decode",1,input.len(),"candidate",new);
    }
}
