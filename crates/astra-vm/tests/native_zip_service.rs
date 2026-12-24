// Independent tests of the shared codec and ZIP implementation.
#[path = "../src/native_services/compression.rs"]
mod compression;
#[path = "../src/native_services/zip.rs"]
mod zip;
#[allow(unused_imports)]
#[path = "../../../std/zlib_bytes.rs"]
mod zlib_bytes;

fn word(bank: &mut [u8], offset: usize, value: i64) {
    bank[offset..offset + 8].copy_from_slice(&value.to_le_bytes())
}
fn desc(bank: &mut [u8], off: usize, fields: &[i64]) {
    for (i, &v) in fields.iter().enumerate() {
        word(bank, off + i * 8, v)
    }
}
fn word_at(bank: &[u8], off: usize) -> i64 {
    i64::from_le_bytes(bank[off..off + 8].try_into().unwrap())
}
fn call(bank: &mut [u8], op: i64, args: [i64; 4]) -> i64 {
    zip::invoke(op, args, bank).unwrap()
}
fn fast(bank: &mut [u8], op: i64, args: [i64; 4]) -> i64 {
    compression::invoke(op, args, bank).unwrap()
}
fn bank() -> Vec<u8> {
    vec![0; 1 << 20]
}

#[test]
fn zlib_and_raw_levels_bounds_trailing_dictionary_and_crc() {
    let mut b = bank();
    let raw = b"abc\0\xff0123456789".repeat(1024);
    b[..raw.len()].copy_from_slice(&raw);
    for level in [0, 1, 6, 9, 12] {
        desc(&mut b, 40000, &[0, raw.len() as i64]);
        for (encode, decode) in [(812, 811), (815, 814)] {
            let n = fast(&mut b, encode, [40000, 50000, 40000, level]);
            assert!(n > 0);
            assert_eq!(
                fast(&mut b, decode, [50000, n, 100000, raw.len() as i64]),
                raw.len() as i64
            );
            assert_eq!(&b[100000..100000 + raw.len()], &raw);
            assert_eq!(
                fast(&mut b, decode, [50000, n, 100000, raw.len() as i64 - 1]),
                -2
            );
            b[50000 + n as usize] = 0;
            assert_eq!(
                fast(&mut b, decode, [50000, n + 1, 100000, raw.len() as i64]),
                -1
            );
            assert_eq!(
                fast(&mut b, decode, [50000, n - 1, 100000, raw.len() as i64]),
                -1
            );
        }
    }
    let n = fast(&mut b, 810, [0, raw.len() as i64, 50000, 40000]);
    b[50000 + n as usize - 1] ^= 1;
    assert_eq!(fast(&mut b, 811, [50000, n, 100000, raw.len() as i64]), -1);
    let dictionary = include_bytes!("fixtures/zip/dictionary.z");
    b[50000..50000 + dictionary.len()].copy_from_slice(dictionary);
    assert_eq!(
        fast(&mut b, 811, [50000, dictionary.len() as i64, 100000, 40000]),
        -3
    );
    assert_eq!(fast(&mut b, 810, [0, 3, 1, 16]), -4);
    assert_eq!(fast(&mut b, 810, [0, 3, 884736, 1]), -4);
    assert_eq!(fast(&mut b, 812, [40000, 50000, 40000, 13]), -4);
    let n = fast(&mut b, 810, [0, 0, 50000, 16]);
    assert_eq!(fast(&mut b, 811, [50000, n, 100000, 0]), 0);
}

fn make_archive(b: &mut [u8], level: i64) -> i64 {
    b[100..107].copy_from_slice(b"main.tx");
    b[120..131].copy_from_slice(b"nested/bin!");
    b[140..146].copy_from_slice(b"empty/");
    b[200..205].copy_from_slice(b"a\0b\xffc");
    b[300..1300].fill(42);
    desc(b, 2000, &[100, 7, 200, 5, 120, 11, 300, 1000, 140, 6, 0, 0]);
    desc(b, 2100, &[2000, 3, level]);
    call(b, 800, [2100, 4000, 10000, 0])
}
#[test]
fn zip_creation_listing_extraction_and_integrity() {
    let mut b = bank();
    let n = make_archive(&mut b, 9);
    assert!(n > 0);
    assert_eq!(call(&mut b, 801, [4000, n, 0, 0]), 3);
    assert_eq!(call(&mut b, 805, [4000, n, 0, 0]), 3);
    assert_eq!(call(&mut b, 802, [4000, n, 1, 18000]), 48);
    assert_eq!(word_at(&b, 18000), 11);
    assert_eq!(word_at(&b, 18008), 1000);
    assert_eq!(word_at(&b, 18032), 8);
    desc(&mut b, 19000, &[20000, 128]);
    assert_eq!(call(&mut b, 803, [4000, n, 1, 19000]), 11);
    assert_eq!(&b[20000..20011], b"nested/bin!");
    desc(&mut b, 19000, &[20000, 5]);
    assert_eq!(call(&mut b, 804, [4000, n, 0, 19000]), 5);
    assert_eq!(&b[20000..20005], b"a\0b\xffc");
    let before = b[20000..20005].to_vec();
    assert_eq!(call(&mut b, 804, [4000, n, 1, 19000]), -6);
    assert_eq!(&b[20000..20005], &before);
    desc(&mut b, 19000, &[20000, 1000]);
    assert_eq!(call(&mut b, 804, [4000, n, 1, 19000]), 1000);
    assert_eq!(&b[20000..21000], &[42; 1000]);
    assert_eq!(call(&mut b, 804, [4000, n, 2, 19000]), 0);
    assert_eq!(call(&mut b, 801, [4000, n - 1, 0, 0]), -3);
    assert_eq!(call(&mut b, 800, [2100, 4000, 1, 0]), -6);
    if let Some(path) = std::env::var_os("MIKASA_ZIP_QA_OUTPUT") {
        std::fs::write(path, &b[4000..4000 + n as usize]).unwrap();
    }
}
#[test]
fn python_zip_formats_and_data_descriptors() {
    for (data, entries, name, expected) in [
        (
            include_bytes!("fixtures/zip/python-regular.zip").as_slice(),
            3,
            1,
            b"hello\0\xff".repeat(200),
        ),
        (
            include_bytes!("fixtures/zip/python-streamed.zip").as_slice(),
            1,
            0,
            b"Mikasa stream\x00\xff".repeat(500),
        ),
    ] {
        let mut b = bank();
        b[..data.len()].copy_from_slice(data);
        let n = data.len() as i64;
        assert_eq!(call(&mut b, 801, [0, n, 0, 0]), entries);
        assert_eq!(call(&mut b, 805, [0, n, 0, 0]), entries);
        desc(&mut b, 20000, &[30000, expected.len() as i64]);
        assert_eq!(
            call(&mut b, 804, [0, n, name, 20000]),
            expected.len() as i64
        );
        assert_eq!(&b[30000..30000 + expected.len()], expected);
    }
}

fn locate(data: &[u8], sig: &[u8]) -> usize {
    data.windows(sig.len()).position(|w| w == sig).unwrap()
}
#[test]
fn rejects_zip_slip_duplicate_symlink_crc_bomb_and_overlap() {
    let mut b = bank();
    let n = make_archive(&mut b, 0);
    assert!(n > 0);
    let base = b[4000..4000 + n as usize].to_vec();
    // Stored first payload immediately follows 30-byte LOCAL header + filename.
    let mut bad = base.clone();
    bad[37] ^= 1;
    b[4000..4000 + bad.len()].copy_from_slice(&bad);
    assert_eq!(call(&mut b, 805, [4000, n, 0, 0]), -8);
    // Keep local and central names consistent but introduce traversal.
    let c = locate(&base, b"PK\x01\x02");
    let mut bad = base.clone();
    bad[30..37].copy_from_slice(b"../x.tx");
    bad[c + 46..c + 53].copy_from_slice(b"../x.tx");
    b[4000..4000 + bad.len()].copy_from_slice(&bad);
    assert_eq!(call(&mut b, 801, [4000, n, 0, 0]), -3);
    let mut bad = base.clone();
    bad[c + 38..c + 42].copy_from_slice(&0xa1ff0000u32.to_le_bytes());
    b[4000..4000 + bad.len()].copy_from_slice(&bad);
    assert_eq!(call(&mut b, 801, [4000, n, 0, 0]), -3);
    let mut bad = base.clone();
    bad[c + 24..c + 28].copy_from_slice(&(2u32 << 20).to_le_bytes());
    b[4000..4000 + bad.len()].copy_from_slice(&bad);
    assert_eq!(call(&mut b, 801, [4000, n, 0, 0]), -7);
    let c2 = c + 46 + 7;
    let mut bad = base.clone();
    bad[c2 + 42..c2 + 46].copy_from_slice(&0u32.to_le_bytes());
    b[4000..4000 + bad.len()].copy_from_slice(&bad);
    assert_eq!(call(&mut b, 801, [4000, n, 0, 0]), -3);
    // User creation rejects traversal and case-insensitive duplicate paths.
    b[100..107].copy_from_slice(b"../x.tx");
    assert_eq!(call(&mut b, 800, [2100, 4000, 10000, 0]), -3);
    b[100..107].copy_from_slice(b"MAIN.TX");
    desc(&mut b, 2032, &[100, 7, 300, 1000]);
    assert_eq!(call(&mut b, 800, [2100, 4000, 10000, 0]), -3);
}

#[test]
fn fast_managed_aliases_reach_upper_bank_without_changing_legacy_limit() {
    let mut b = bank();
    b[900000..900004].copy_from_slice(b"\0a\xffb");
    desc(&mut b, 910000, &[900000, 4]);
    assert_eq!(fast(&mut b, 812, [910000, 920000, 128, 9]), -4);
    let n = fast(&mut b, 818, [910000, 920000, 128, 9]);
    assert!(n > 0);
    assert_eq!(fast(&mut b, 817, [920000, n, 1048572, 4]), 4);
    assert_eq!(&b[1048572..], b"\0a\xffb");
    assert_eq!(fast(&mut b, 817, [920000, n, 1048573, 4]), -4);
    assert_eq!(fast(&mut b, 816, [900000, 4, 900001, 64]), -4);
    let raw = fast(&mut b, 819, [900000, 4, 920000, 128]);
    assert!(raw > 0);
    assert_eq!(fast(&mut b, 820, [920000, raw, 1048572, 4]), 4);
    let raw_level = fast(&mut b, 821, [910000, 920000, 128, 12]);
    assert!(raw_level > 0);
    assert_eq!(fast(&mut b, 820, [920000, raw_level, 1048572, 4]), 4);
    assert_eq!(&b[1048572..], b"\0a\xffb");
}
