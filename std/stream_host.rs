//! Byte stream primitives for the same Mikasa codecs on VM, JIT and generated Rust.
use std::io::{Read, Write};

fn span(bank: &[u8], start: i64, len: i64) -> Result<std::ops::Range<usize>, String> {
    let start = usize::try_from(start).map_err(|_| "negative stream offset")?;
    let len = usize::try_from(len).map_err(|_| "negative stream length")?;
    let end = start
        .checked_add(len)
        .filter(|n| *n <= bank.len())
        .ok_or("stream span outside byte bank")?;
    Ok(start..end)
}

pub fn read(bank: &mut [u8], at: i64, len: i64) -> Result<i64, String> {
    let range = span(bank, at, len)?;
    std::io::stdin()
        .lock()
        .read(&mut bank[range])
        .map(|n| n as i64)
        .map_err(|e| e.to_string())
}
pub fn write(bank: &[u8], at: i64, len: i64) -> Result<(), String> {
    let range = span(bank, at, len)?;
    let mut out = std::io::stdout().lock();
    out.write_all(&bank[range])
        .and_then(|()| out.flush())
        .map_err(|e| e.to_string())
}

// Consume the table built by std/native/base64.mika. Stop before a
// non-alphabet pair so its padding and validation path handles the tail.
pub fn pairs(
    bank: &mut [u8],
    src: i64,
    dst: i64,
    n: i64,
    table: i64,
    decode: bool,
) -> Result<i64, String> {
    let (step, width, table_size) = if decode { (4, 3, 131072) } else { (3, 4, 8192) };
    let input = span(bank, src, n)?;
    if input.len() % step != 0 {
        return Err("invalid base64 block size".into());
    }
    let output = span(bank, dst, (input.len() / step * width) as i64)?;
    let table = span(bank, table, table_size)?;
    for (i, (from, to)) in input.step_by(step).zip(output.step_by(width)).enumerate() {
        let pair = |at| u16::from_le_bytes([bank[at], bank[at + 1]]) as usize;
        if decode {
            let hi = pair(table.start + 2 * pair(from));
            let lo = pair(table.start + 2 * pair(from + 2));
            if hi > 4095 || lo > 4095 {
                return Ok((i * step) as i64);
            }
            let bytes = ((hi << 12 | lo) as u32).to_be_bytes();
            bank[to..to + 3].copy_from_slice(&bytes[1..]);
        } else {
            let x = u32::from_be_bytes([0, bank[from], bank[from + 1], bank[from + 2]]) as usize;
            let hi = pair(table.start + 2 * (x >> 12));
            let lo = pair(table.start + 2 * (x & 4095));
            bank[to..to + 4].copy_from_slice(&((hi | lo << 16) as u32).to_le_bytes());
        }
    }
    Ok(n)
}
