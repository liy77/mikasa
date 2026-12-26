//! Checked bank adapter for shared PDF engine.
#[path = "../../../../std/native_pdf.rs"]
mod engine;
use engine::{Pdfs, CAPACITY, INVALID};
use std::path::Path;
pub(crate) type PdfState = Pdfs;
fn range(bank: &[u8], at: i64, n: i64) -> Result<std::ops::Range<usize>, i64> {
    let a = usize::try_from(at).map_err(|_| INVALID)?;
    let n = usize::try_from(n).map_err(|_| INVALID)?;
    let end = a
        .checked_add(n)
        .filter(|e| *e <= bank.len())
        .ok_or(INVALID)?;
    Ok(a..end)
}
fn text(data: &[u8]) -> Result<&str, i64> {
    std::str::from_utf8(data).map_err(|_| INVALID)
}
fn words<const N: usize>(data: &[u8]) -> Result<[i64; N], i64> {
    if data.len() != N * 8 {
        return Err(INVALID);
    }
    let mut out = [0; N];
    for (v, c) in out.iter_mut().zip(data.as_chunks::<8>().0) {
        *v = i64::from_le_bytes(*c);
    }
    Ok(out)
}
fn path(data: &[u8]) -> Result<&Path, i64> {
    if data.is_empty() || data.len() > 4096 {
        return Err(INVALID);
    }
    Ok(Path::new(text(data)?))
}
impl Pdfs {
    pub(super) fn invoke(&mut self, op: i64, a: [i64; 4], bank: &mut [u8]) -> Result<i64, String> {
        let result = (|| match op {
            1160 => self.create(),
            1161 => self.open(path(&bank[range(bank, a[1], a[2])?])?),
            1162 => self.count(a[0]),
            1163 => self.add_page(a[0], a[1], a[2]),
            1164 => {
                let data = &bank[range(bank, a[2], a[3])?];
                if data.len() < 32 {
                    return Err(INVALID);
                }
                let [x, y, size, color] = words(&data[..32])?;
                self.text(a[0], a[1], x, y, size, color, text(&data[32..])?)
            }
            1165 => self.line(a[0], a[1], words(&bank[range(bank, a[2], a[3])?])?),
            1166 => self.rect(a[0], a[1], words(&bank[range(bank, a[2], a[3])?])?),
            1167 => self.save(a[0], path(&bank[range(bank, a[1], a[2])?])?),
            1168 => self.set_info(a[0], a[1], text(&bank[range(bank, a[2], a[3])?])?),
            1169 | 1170 => {
                let value = if op == 1169 {
                    self.info(a[0], a[1])?
                } else {
                    self.extract(a[0], a[1])?
                };
                let bytes = value.as_bytes();
                if a[3] == 0 {
                    return Ok(bytes.len() as i64);
                }
                let r = range(bank, a[2], a[3])?;
                if bytes.len() > r.len() {
                    return Err(CAPACITY);
                }
                bank[r.start..r.start + bytes.len()].copy_from_slice(bytes);
                Ok(bytes.len() as i64)
            }
            1171 | 1172 => self.extent(a[0], a[1], if op == 1171 { 0 } else { 1 }),
            1173 => self.close(a[0]),
            1174 => self.status(a[0]),
            1175 => self.subset(a[0], a[1], a[2]),
            1176 => self.merge(a[0], a[1]),
            1177 => {
                let data = &bank[range(bank, a[2], a[3])?];
                if data.len() < 32 {
                    return Err(INVALID);
                }
                self.image(a[0], a[1], words(&data[..32])?, path(&data[32..])?)
            }
            1554 => self.ellipse(a[0], a[1], words(&bank[range(bank, a[2], a[3])?])?),
            _ => Err(INVALID),
        })();
        Ok(result.unwrap_or_else(|e| e))
    }
}
