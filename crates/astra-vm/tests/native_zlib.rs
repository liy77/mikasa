//! Freestanding Linux x86-64 zlib interoperability and bounds tests. The
//! fixture writer below is independent of the Mikasa encoder/decoder.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

const FILTER: &str = include_str!("../../../examples/native/zlib_filter.mika");

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "astra-native-zlib-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn build(&self, source: &str) -> PathBuf {
        let entry = self.0.join("main.mika");
        let exe = self.0.join("program");
        fs::write(&entry, source).unwrap();
        passed(
            Command::new(env!("CARGO_BIN_EXE_astra"))
                .args(["build", "--native", "--target", "linux-x86_64"])
                .arg(&entry)
                .arg("-o")
                .arg(&exe)
                .env("PATH", self.0.join("no-external-tools"))
                .output()
                .unwrap(),
        );
        // Static, freestanding ET_EXEC. Inspect program headers (not section
        // names, which could lie) to exclude both dynamic linking and an
        // interpreter. These offsets follow the ELF64 little-endian header.
        let binary = fs::read(&exe).unwrap();
        assert_eq!(&binary[..6], b"\x7fELF\x02\x01");
        let phoff = u64::from_le_bytes(binary[32..40].try_into().unwrap()) as usize;
        let phentsize = u16::from_le_bytes(binary[54..56].try_into().unwrap()) as usize;
        let phnum = u16::from_le_bytes(binary[56..58].try_into().unwrap()) as usize;
        for entry in binary[phoff..phoff + phentsize * phnum].chunks_exact(phentsize) {
            assert!(!matches!(
                u32::from_le_bytes(entry[..4].try_into().unwrap()),
                2 | 3
            ));
        }
        exe
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(exe: &Path, mode: &str, bytes: &[u8]) -> Output {
    let mut child = Command::new(exe)
        .arg(mode)
        .env("PATH", exe.parent().unwrap().join("no-external-tools"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    std::thread::scope(|scope| {
        let feeder = scope.spawn(move || input.write_all(bytes));
        let output = child.wait_with_output().unwrap();
        if let Err(error) = feeder.join().unwrap() {
            assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe);
            assert!(!output.status.success());
        }
        output
    })
}

fn passed(output: Output) -> Vec<u8> {
    assert!(
        output.status.success(),
        "{}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn returned_error(output: Output, message: &str) {
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains(message),
        "{output:?}"
    );
}

// Emits integers least-significant bit first. Canonical Huffman codes have
// their most-significant bit first and use `code`.
#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    position: usize,
}

impl Bits {
    fn bits(&mut self, raw: usize, width: usize) {
        for bit in 0..width {
            if self.position.is_multiple_of(8) {
                self.bytes.push(0);
            }
            *self.bytes.last_mut().unwrap() |= (((raw >> bit) & 1) << (self.position % 8)) as u8;
            self.position += 1;
        }
    }

    fn code(&mut self, raw: usize, width: usize) {
        for bit in (0..width).rev() {
            self.bits((raw >> bit) & 1, 1);
        }
    }

    fn zlib(self, raw: &[u8]) -> Vec<u8> {
        let mut wrapped = vec![0x78, 0x01];
        wrapped.extend(self.bytes);
        let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), &v| {
            let a = (a + u32::from(v)) % 65521;
            (a, (b + a) % 65521)
        });
        wrapped.extend(((b << 16) | a).to_be_bytes());
        wrapped
    }
}

fn fixed_symbol(bits: &mut Bits, symbol: usize) {
    match symbol {
        0..=143 => bits.code(symbol + 48, 8),
        144..=255 => bits.code(symbol - 144 + 400, 9),
        256..=279 => bits.code(symbol - 256, 7),
        280..=287 => bits.code(symbol - 280 + 192, 8),
        _ => unreachable!(),
    }
}

fn fixed_literals(data: &[u8]) -> Vec<u8> {
    let mut bits = Bits::default();
    bits.bits(3, 3);
    for byte in data {
        fixed_symbol(&mut bits, usize::from(*byte));
    }
    fixed_symbol(&mut bits, 256);
    bits.zlib(data)
}

fn stored(data: &[u8]) -> Vec<u8> {
    let mut bits = Bits::default();
    let chunks = data.len().div_ceil(65535).max(1);
    for i in 0..chunks {
        let chunk = &data[i * 65535..data.len().min((i + 1) * 65535)];
        bits.bits(usize::from(i + 1 == chunks), 8);
        bits.bits(chunk.len(), 16);
        bits.bits(0xffff ^ chunk.len(), 16);
        for &byte in chunk {
            bits.bits(usize::from(byte), 8);
        }
    }
    bits.zlib(data)
}

fn dynamic_prefix(lengths: &[usize; 19]) -> Bits {
    let mut bits = Bits::default();
    bits.bits(5, 3); // BFINAL=1, BTYPE=2 (dynamic).
    bits.bits(0, 5); // 257 lit/length codes.
    bits.bits(0, 5); // One distance code.
    bits.bits(15, 4); // All 19 code-length code lengths.
    for code in [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ] {
        bits.bits(lengths[code], 3);
    }
    bits
}

/// A valid complete dynamic tree with depths 1 through 15. Empty distance
/// tree is legal because the block never emits a backreference.
fn dynamic_long_codes(data: &[u8]) -> Vec<u8> {
    let mut lengths = [4; 19];
    lengths[16..].fill(0);
    let mut bits = dynamic_prefix(&lengths);
    for width in 1..=15 {
        bits.code(width, 4);
    }
    for _ in 15..256 {
        bits.code(0, 4);
    }
    bits.code(15, 4); // end-of-block length
    bits.code(0, 4); // unused distance
    for &symbol in data {
        let width = usize::from(symbol) + 1;
        bits.code((1 << width) - 2, width);
    }
    bits.code(32767, 15);
    bits.zlib(data)
}

#[test]
fn decodes_independent_stored_fixed_and_dynamic_streams() {
    let tmp = Temp::new();
    let exe = tmp.build(FILTER);
    let raw: Vec<_> = (0..70_000).map(|i| (i * 107) as u8).collect();
    let long: Vec<_> = (0..32768).map(|i| (14 - i % 15) as u8).collect();
    for (packed, expected) in [
        (stored(&[]), &[][..]),
        (stored(&raw), &raw[..]),
        (fixed_literals(&raw), &raw[..]),
        (dynamic_long_codes(&long), &long[..]),
    ] {
        assert_eq!(passed(run(&exe, "d", &packed)), expected);
    }
    // Compression must actually take advantage of repetitions. Wires contain
    // ordinary zlib headers: 0x7801, then a final fixed DEFLATE block.
    let repetitive = b"Moon moon stars! \0".repeat(4096);
    let compressed = passed(run(&exe, "c", &repetitive));
    assert!(compressed.len() < repetitive.len() / 8);
    assert_eq!(&compressed[..2], &[0x78, 0x01]);
    assert_eq!(passed(run(&exe, "d", &compressed)), repetitive);
}

#[test]
fn rejects_truncation_checksum_bad_trees_trailing_data_and_output_expansion() {
    let tmp = Temp::new();
    let exe = tmp.build(FILTER);
    let valid = dynamic_long_codes(&[14, 0, 13, 12, 0, 8, 14]);
    for end in 0..valid.len() {
        // Every prefix is missing at least part of its single RFC 1950 frame.
        returned_error(run(&exe, "d", &valid[..end]), "corrupt");
    }
    let mut corrupt = valid.clone();
    *corrupt.last_mut().unwrap() ^= 1;
    returned_error(run(&exe, "d", &corrupt), "corrupt");
    let mut trailing = valid.clone();
    trailing.extend_from_slice(&valid);
    returned_error(run(&exe, "d", &trailing), "trailing");
    let mut invalid_stored = stored(&[1, 2, 3]);
    invalid_stored[5] ^= 1;
    returned_error(run(&exe, "d", &invalid_stored), "corrupt");
    let mut reserved = Bits::default();
    reserved.bits(7, 3);
    returned_error(run(&exe, "d", &reserved.zlib(&[])), "corrupt");
    let too_many_codes = dynamic_prefix(&[1; 19]).zlib(&[]);
    returned_error(run(&exe, "d", &too_many_codes), "corrupt");
    let mut lengths = [0; 19];
    lengths[0] = 1;
    lengths[16] = 1;
    let mut repeat_first = dynamic_prefix(&lengths);
    repeat_first.code(1, 1);
    repeat_first.bits(0, 2);
    returned_error(run(&exe, "d", &repeat_first.zlib(&[])), "corrupt");
    let mut no_history = Bits::default();
    no_history.bits(3, 3);
    fixed_symbol(&mut no_history, 257);
    no_history.code(0, 5);
    fixed_symbol(&mut no_history, 256);
    returned_error(run(&exe, "d", &no_history.zlib(&[])), "corrupt");

    // A legal 257-byte distance with the normal 32 KiB window must fail if
    // the same body is wrapped with a valid header advertising only 256 bytes.
    let mut too_far = Bits::default();
    too_far.bits(3, 3);
    for _ in 0..257 {
        fixed_symbol(&mut too_far, 0);
    }
    fixed_symbol(&mut too_far, 257);
    too_far.code(16, 5);
    too_far.bits(0, 7);
    fixed_symbol(&mut too_far, 256);
    let mut compressed = too_far.zlib(&[0; 260]);
    assert_eq!(passed(run(&exe, "d", &compressed)), [0; 260]);
    compressed[..2].copy_from_slice(&[0x08, 0x1d]);
    returned_error(run(&exe, "d", &compressed), "corrupt");

    let dict = [0x78, 0x20, 0, 0, 0, 0, 3, 0, 0, 0, 0, 1];
    returned_error(run(&exe, "d", &dict), "dictionary");

    // Independently encode one literal, then overlapping distance-one matches
    // with length code 285 (=258). Compressed input < 4 KiB, decoded > 484 KiB.
    let mut expansion = Bits::default();
    expansion.bits(3, 3);
    fixed_symbol(&mut expansion, 0);
    for _ in 0..2000 {
        fixed_symbol(&mut expansion, 285);
        expansion.code(0, 5);
    }
    fixed_symbol(&mut expansion, 256);
    returned_error(
        run(&exe, "d", &expansion.zlib(&vec![0; 1 + 258 * 2000])),
        "output capacity",
    );
}

#[test]
fn imported_functions_check_spans_and_compose_under_the_io_contract() {
    let tmp = Temp::new();
    let source = r#"
import { zlib_buffer_limit, zlib_compress } from @zlib
import { zlib_decompress } from @zlib
#[needs(io)]
func main() {
    mut limit = zlib_buffer_limit()
    println(zlib_compress(0, 0, 128, 32))
    println(zlib_decompress(128, 8, 512, 0))
    println(zlib_compress(0, 7, 3, 64))
    println(zlib_decompress(limit, 1, 128, 32))
    println(zlib_decompress(9223372036854775807, 1, 0, 32))
    println(zlib_compress(0, 0, 128, 7))
}
"#;
    let exe = tmp.build(source);
    assert_eq!(
        passed(Command::new(exe).output().unwrap()),
        b"8\n0\n-4\n-4\n-4\n-2\n"
    );

    let path = tmp.0.join("main.mika");
    fs::write(&path, source.replace("#[needs(io)]", "#[needs()]")).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_astra"))
        .args(["build", "--native", "--target", "linux-x86_64"])
        .arg(path)
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("requires capability io"));
}
