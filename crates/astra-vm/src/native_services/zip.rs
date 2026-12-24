//! Strict, bounded ZIP32 stored/DEFLATE archive operations. No filesystem
//! extraction, no unsafe code, support ordinary local/central records and
//! validated 32-bit data descriptors.
use super::compression::compress;
use crate::zlib_bytes::decompress;
use std::{collections::BTreeMap, ops::Range};
const BAD: i64 = -3;
const ARG: i64 = -4;
const SMALL: i64 = -6;
const LIMIT: i64 = -7;
const CRC: i64 = -8;
const MAX_ENTRIES: usize = 256;
const MAX_MEMBER: usize = 1 << 20;
const MAX_TOTAL: usize = 8 << 20;
const MAX_NAME: usize = 1024;
const LOCAL: u32 = 0x04034b50;
const CENTRAL: u32 = 0x02014b50;
const EOCD: u32 = 0x06054b50;
const DESCRIPTOR: u32 = 0x08074b50;
type ZResult<T> = Result<T, i64>;

fn span(bank: &[u8], off: i64, len: i64) -> ZResult<Range<usize>> {
    let start = usize::try_from(off).map_err(|_| ARG)?;
    let n = usize::try_from(len).map_err(|_| ARG)?;
    let end = start.checked_add(n).ok_or(ARG)?;
    if end > bank.len() {
        return Err(ARG);
    }
    Ok(start..end)
}
fn bytes(bank: &[u8], off: i64, len: i64) -> ZResult<&[u8]> {
    Ok(&bank[span(bank, off, len)?])
}
fn words<const N: usize>(bank: &[u8], off: i64) -> ZResult<[i64; N]> {
    let mut r = [0; N];
    for (v, s) in r
        .iter_mut()
        .zip(bytes(bank, off, (N * 8) as i64)?.chunks_exact(8))
    {
        *v = i64::from_le_bytes(s.try_into().unwrap())
    }
    Ok(r)
}
fn slice(b: &[u8], o: usize, n: usize) -> ZResult<&[u8]> {
    b.get(o..o.checked_add(n).ok_or(BAD)?).ok_or(BAD)
}
fn u16at(b: &[u8], o: usize) -> ZResult<u16> {
    Ok(u16::from_le_bytes(slice(b, o, 2)?.try_into().unwrap()))
}
fn u32at(b: &[u8], o: usize) -> ZResult<u32> {
    Ok(u32::from_le_bytes(slice(b, o, 4)?.try_into().unwrap()))
}
fn p16(v: &mut Vec<u8>, n: u16) {
    v.extend_from_slice(&n.to_le_bytes())
}
fn p32(v: &mut Vec<u8>, n: u32) {
    v.extend_from_slice(&n.to_le_bytes())
}
fn checksum(b: &[u8]) -> u32 {
    zlib_rs::crc32::crc32(0, b)
}

// Names must be UTF-8 safe relative file/directory paths. Reject path
// traversal, platform-specific aliases, alternate separators, device names,
// controls, and ambiguous trailing spaces/dots even though this API never
// writes files to disk.
fn name(raw: &[u8]) -> ZResult<(&str, bool)> {
    if raw.is_empty() || raw.len() > MAX_NAME {
        return Err(BAD);
    }
    let path = std::str::from_utf8(raw).map_err(|_| BAD)?;
    if path.starts_with('/')
        || path
            .chars()
            .any(|c| c.is_control() || matches!(c, '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*'))
    {
        return Err(BAD);
    }
    let dir = path.ends_with('/');
    let base = if dir { &path[..path.len() - 1] } else { path };
    for part in base.split('/') {
        if part.is_empty() || part == "." || part == ".." || part.ends_with(['.', ' ']) {
            return Err(BAD);
        }
        let stem = part
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end_matches(' ')
            .to_ascii_uppercase();
        if matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) || stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|n| {
                matches!(
                    n,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        {
            return Err(BAD);
        }
    }
    Ok((path, dir))
}
fn add_name(names: &mut BTreeMap<String, bool>, path: &str, dir: bool) -> ZResult<()> {
    let key = path.trim_end_matches('/').to_lowercase();
    if names.insert(key, dir).is_some() {
        return Err(BAD);
    }
    Ok(())
}
fn check_tree(names: &BTreeMap<String, bool>) -> ZResult<()> {
    for path in names.keys() {
        for (i, _) in path.match_indices('/') {
            if names.get(&path[..i]) == Some(&false) {
                return Err(BAD);
            }
        }
    }
    Ok(())
}

// Reject ZIP64, AES, and conflicting Unicode name extras. Unknown metadata
// is ignored safely; the authoritative filename is validated in both headers.
fn extras(mut extra: &[u8], filename: &[u8]) -> ZResult<()> {
    while !extra.is_empty() {
        let key = u16at(extra, 0)?;
        let len = u16at(extra, 2)? as usize;
        let val = slice(extra, 4, len)?;
        if matches!(key, 0x0001 | 0x9901) {
            return Err(BAD);
        }
        if key == 0x7075
            && (val.first() != Some(&1)
                || u32at(val, 1)? != checksum(filename)
                || val.get(5..) != Some(filename))
        {
            return Err(BAD);
        }
        extra = &extra[4 + len..];
    }
    Ok(())
}
#[derive(Debug)]
struct Entry<'a> {
    name: &'a [u8],
    dir: bool,
    method: u16,
    crc: u32,
    raw: usize,
    compressed: usize,
    data: Range<usize>,
}
fn parse(archive: &[u8]) -> ZResult<Vec<Entry<'_>>> {
    if archive.len() < 22 || archive.len() > MAX_MEMBER {
        return Err(BAD);
    }
    // Find only an EOCD whose declared comment ends exactly at EOF.
    let start = archive.len().saturating_sub(22 + 65535);
    let end = (start..=archive.len() - 22)
        .rev()
        .find(|&i| {
            u32at(archive, i) == Ok(EOCD)
                && u16at(archive, i + 20).is_ok_and(|n| i + 22 + n as usize == archive.len())
        })
        .ok_or(BAD)?;
    if u16at(archive, end + 4)? != 0 || u16at(archive, end + 6)? != 0 {
        return Err(BAD);
    }
    let count = u16at(archive, end + 10)? as usize;
    if u16at(archive, end + 8)? as usize != count {
        return Err(BAD);
    }
    if count > MAX_ENTRIES {
        return Err(LIMIT);
    }
    let csize = u32at(archive, end + 12)? as usize;
    let cstart = u32at(archive, end + 16)? as usize;
    if cstart.checked_add(csize) != Some(end) {
        return Err(BAD);
    }
    let mut at = cstart;
    let mut entries = Vec::with_capacity(count);
    let mut locals = Vec::with_capacity(count);
    let mut names = BTreeMap::new();
    let mut total = 0usize;
    for _ in 0..count {
        if at.checked_add(46).is_none_or(|n| n > end) || u32at(archive, at)? != CENTRAL {
            return Err(BAD);
        }
        let flags = u16at(archive, at + 8)?;
        let method = u16at(archive, at + 10)?;
        // UTF-8, data descriptor, and DEFLATE option bits only.
        if flags & !0x080e != 0 || !matches!(method, 0 | 8) || (method == 0 && flags & 6 != 0) {
            return Err(BAD);
        }
        if u16at(archive, at + 34)? != 0 {
            return Err(BAD);
        }
        let crc = u32at(archive, at + 16)?;
        let comp = u32at(archive, at + 20)? as usize;
        let raw = u32at(archive, at + 24)? as usize;
        if raw > MAX_MEMBER || comp > MAX_MEMBER {
            return Err(LIMIT);
        }
        total = total.checked_add(raw).ok_or(LIMIT)?;
        if total > MAX_TOTAL {
            return Err(LIMIT);
        }
        if method == 0 && raw != comp {
            return Err(BAD);
        }
        let nl = u16at(archive, at + 28)? as usize;
        let xl = u16at(archive, at + 30)? as usize;
        let cl = u16at(archive, at + 32)? as usize;
        let attrs = u32at(archive, at + 38)?;
        let local = u32at(archive, at + 42)? as usize;
        let next = at + 46 + nl + xl + cl;
        if next > end {
            return Err(BAD);
        }
        let filename = slice(archive, at + 46, nl)?;
        let (path, dir) = name(filename)?;
        if flags & 0x0800 == 0 && !filename.is_ascii() {
            return Err(BAD);
        }
        add_name(&mut names, path, dir)?;
        // Reject symlinks and all special file types, not only Unix-host ZIPs.
        let kind = (attrs >> 16) & 0xf000;
        if !matches!(kind, 0 | 0x4000 | 0x8000)
            || (kind == 0x4000 && !dir)
            || (kind == 0x8000 && dir)
            || (attrs & 0x10 != 0 && !dir)
            || (dir && raw != 0)
        {
            return Err(BAD);
        }
        extras(slice(archive, at + 46 + nl, xl)?, filename)?;
        if local.checked_add(30).is_none_or(|n| n > cstart) || u32at(archive, local)? != LOCAL {
            return Err(BAD);
        }
        if u16at(archive, local + 6)? != flags || u16at(archive, local + 8)? != method {
            return Err(BAD);
        }
        let lcrc = u32at(archive, local + 14)?;
        let lcomp = u32at(archive, local + 18)? as usize;
        let lraw = u32at(archive, local + 22)? as usize;
        if flags & 8 == 0 {
            if (lcrc, lcomp, lraw) != (crc, comp, raw) {
                return Err(BAD);
            }
        } else if (lcrc != 0 && lcrc != crc)
            || (lcomp != 0 && lcomp != comp)
            || (lraw != 0 && lraw != raw)
        {
            return Err(BAD);
        }
        let lnl = u16at(archive, local + 26)? as usize;
        let lxl = u16at(archive, local + 28)? as usize;
        let ds = local + 30 + lnl + lxl;
        if ds > cstart || slice(archive, local + 30, lnl)? != filename {
            return Err(BAD);
        }
        extras(slice(archive, local + 30 + lnl, lxl)?, filename)?;
        let de = ds.checked_add(comp).ok_or(BAD)?;
        if de > cstart {
            return Err(BAD);
        }
        let mut lend = de;
        if flags & 8 != 0 {
            // A signature is optional. If the CRC happens to equal the
            // signature, accept the unsigned form only when its fields match.
            let valid = |o: usize| {
                o.checked_add(12).is_some_and(|e| e <= cstart)
                    && u32at(archive, o) == Ok(crc)
                    && u32at(archive, o + 4) == Ok(comp as u32)
                    && u32at(archive, o + 8) == Ok(raw as u32)
            };
            if u32at(archive, de) == Ok(DESCRIPTOR) && valid(de + 4) {
                lend = de + 16
            } else if valid(de) {
                lend = de + 12
            } else {
                return Err(BAD);
            }
        }
        locals.push(local..lend);
        entries.push(Entry {
            name: filename,
            dir,
            method,
            crc,
            raw,
            compressed: comp,
            data: ds..de,
        });
        at = next;
    }
    if at != end {
        return Err(BAD);
    }
    check_tree(&names)?;
    locals.sort_unstable_by_key(|r| r.start);
    if locals.windows(2).any(|pair| pair[0].end > pair[1].start) {
        return Err(BAD);
    }
    Ok(entries)
}
fn extract(archive: &[u8], entry: &Entry<'_>, capacity: usize) -> ZResult<Vec<u8>> {
    if entry.raw > capacity {
        return Err(SMALL);
    }
    let input = &archive[entry.data.clone()];
    let raw = if entry.method == 0 {
        input.to_vec()
    } else {
        decompress(input, entry.raw, false).map_err(|_| BAD)?
    };
    if raw.len() != entry.raw {
        return Err(BAD);
    }
    if checksum(&raw) != entry.crc {
        return Err(CRC);
    }
    Ok(raw)
}

fn create(bank: &[u8], descriptor: i64, capacity: usize) -> ZResult<Vec<u8>> {
    let [table, count, level] = words::<3>(bank, descriptor)?;
    let count = usize::try_from(count).map_err(|_| ARG)?;
    if count > MAX_ENTRIES {
        return Err(LIMIT);
    }
    if !(0..=12).contains(&level) {
        return Err(ARG);
    }
    let table_range = span(bank, table, (count * 32) as i64)?;
    let mut local = Vec::new();
    let mut central = Vec::new();
    let mut names = BTreeMap::new();
    let mut total = 0usize;
    for fields in bank[table_range].chunks_exact(32) {
        let mut fields = fields
            .chunks_exact(8)
            .map(|w| i64::from_le_bytes(w.try_into().unwrap()));
        let filename = bytes(bank, fields.next().unwrap(), fields.next().unwrap())?;
        let raw = bytes(bank, fields.next().unwrap(), fields.next().unwrap())?;
        let (path, dir) = name(filename)?;
        add_name(&mut names, path, dir)?;
        if dir && !raw.is_empty() {
            return Err(BAD);
        }
        total = total.checked_add(raw.len()).ok_or(LIMIT)?;
        if raw.len() > MAX_MEMBER || total > MAX_TOTAL {
            return Err(LIMIT);
        }
        let compressed = if level == 0 || raw.is_empty() {
            None
        } else {
            Some(compress(raw, level as i32, false).map_err(|_| BAD)?)
        };
        // A stored member is smaller if DEFLATE expands incompressible data.
        let (method, data) = match compressed.as_ref() {
            Some(z) if z.len() < raw.len() => (8, z.as_slice()),
            _ => (0, raw),
        };
        let projected = local
            .len()
            .checked_add(30 + filename.len() + data.len())
            .and_then(|n| n.checked_add(central.len() + 46 + filename.len() + 22))
            .ok_or(LIMIT)?;
        if projected > capacity {
            return Err(SMALL);
        }
        let crc = checksum(raw);
        let offset = local.len() as u32;
        p32(&mut local, LOCAL);
        p16(&mut local, 20);
        p16(&mut local, 0x0800);
        p16(&mut local, method);
        p16(&mut local, 0);
        p16(&mut local, 0x21); // DOS epoch 1980-01-01
        p32(&mut local, crc);
        p32(&mut local, data.len() as u32);
        p32(&mut local, raw.len() as u32);
        p16(&mut local, filename.len() as u16);
        p16(&mut local, 0);
        local.extend_from_slice(filename);
        local.extend_from_slice(data);
        p32(&mut central, CENTRAL);
        p16(&mut central, 0x0314);
        p16(&mut central, 20);
        p16(&mut central, 0x0800);
        p16(&mut central, method);
        p16(&mut central, 0);
        p16(&mut central, 0x21);
        p32(&mut central, crc);
        p32(&mut central, data.len() as u32);
        p32(&mut central, raw.len() as u32);
        p16(&mut central, filename.len() as u16);
        p16(&mut central, 0);
        p16(&mut central, 0); // extra/comment lengths
        p16(&mut central, 0);
        p16(&mut central, 0); // disk/internal attributes
        p32(&mut central, if dir { 0x41ed0010 } else { 0x81a40000 }); // POSIX directory/regular 0755/0644
        p32(&mut central, offset);
        central.extend_from_slice(filename);
    }
    check_tree(&names)?;
    if local.len() + central.len() + 22 > capacity {
        return Err(SMALL);
    }
    let cs = central.len() as u32;
    let co = local.len() as u32;
    local.extend_from_slice(&central);
    p32(&mut local, EOCD);
    p16(&mut local, 0);
    p16(&mut local, 0);
    p16(&mut local, count as u16);
    p16(&mut local, count as u16);
    p32(&mut local, cs);
    p32(&mut local, co);
    p16(&mut local, 0);
    Ok(local)
}
fn output(bank: &mut [u8], dest: Range<usize>, value: &[u8]) -> ZResult<i64> {
    if value.len() > dest.len() {
        return Err(SMALL);
    }
    bank[dest.start..dest.start + value.len()].copy_from_slice(value);
    Ok(value.len() as i64)
}
fn index(n: i64, count: usize) -> ZResult<usize> {
    let n = usize::try_from(n).map_err(|_| ARG)?;
    if n >= count {
        return Err(ARG);
    }
    Ok(n)
}
fn op(op: i64, args: [i64; 4], bank: &mut [u8]) -> ZResult<i64> {
    let [a, b, c, d] = args;
    if op == 800 {
        if d != 0 {
            return Err(ARG);
        }
        let dst = span(bank, b, c)?;
        let archive = create(bank, a, dst.len())?;
        return output(bank, dst, &archive);
    }
    let source = span(bank, a, b)?;
    let archive = &bank[source];
    let entries = parse(archive)?;
    match op {
        801 => {
            if c != 0 || d != 0 {
                return Err(ARG);
            }
            Ok(entries.len() as i64)
        }
        805 => {
            if c != 0 || d != 0 {
                return Err(ARG);
            }
            for e in &entries {
                extract(archive, e, e.raw)?;
            }
            Ok(entries.len() as i64)
        }
        802 | 803 | 804 => {
            let entry = &entries[index(c, entries.len())?];
            let dst = if op == 802 {
                span(bank, d, 48)?
            } else {
                let [off, cap] = words::<2>(bank, d)?;
                span(bank, off, cap)?
            };
            let result = match op {
                802 => [
                    entry.name.len() as i64,
                    entry.raw as i64,
                    entry.compressed as i64,
                    entry.crc as i64,
                    entry.method as i64,
                    i64::from(entry.dir),
                ]
                .iter()
                .flat_map(|n| n.to_le_bytes())
                .collect(),
                803 => entry.name.to_vec(),
                _ => extract(archive, entry, dst.len())?,
            };
            output(bank, dst, &result)
        }
        _ => Err(ARG),
    }
}
pub(super) fn invoke(operation: i64, args: [i64; 4], bank: &mut [u8]) -> Result<i64, String> {
    Ok(op(operation, args, bank).unwrap_or_else(|e| e))
}
