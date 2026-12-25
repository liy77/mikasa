// Thin bounded bank adapter for shared @image engine.
#[allow(dead_code)]
#[path = "../../../../std/native_image.rs"]
mod engine;

use engine::{Images, CAPACITY, INVALID};
use std::path::Path;

pub(crate) type ImageState = Images;

fn range(bank: &[u8], offset: i64, count: i64) -> Result<std::ops::Range<usize>, i64> {
    let start = usize::try_from(offset).map_err(|_| INVALID)?;
    let count = usize::try_from(count).map_err(|_| INVALID)?;
    let end = start
        .checked_add(count)
        .filter(|end| *end <= bank.len())
        .ok_or(INVALID)?;
    Ok(start..end)
}
fn path(bank: &[u8], offset: i64, count: i64) -> Result<&Path, i64> {
    let r = range(bank, offset, count)?;
    let s = std::str::from_utf8(&bank[r]).map_err(|_| INVALID)?;
    Ok(Path::new(s))
}
fn coord(value: i64) -> Result<usize, i64> {
    usize::try_from(value).map_err(|_| INVALID)
}
fn words(bank: &[u8], offset: i64, count: i64) -> Result<[i64; 4], i64> {
    if count != 32 {
        return Err(INVALID);
    }
    let bytes = &bank[range(bank, offset, count)?];
    let mut out = [0; 4];
    for (v, b) in out.iter_mut().zip(bytes.chunks_exact(8)) {
        *v = i64::from_le_bytes(b.try_into().unwrap());
    }
    Ok(out)
}

impl Images {
    pub(super) fn invoke(&mut self, op: i64, a: [i64; 4], bank: &mut [u8]) -> Result<i64, String> {
        let result = (|| match op {
            1000 => self.create(a[0], a[1], a[2]),
            1001 => self.width(a[0]),
            1002 => self.height(a[0]),
            1003 => self.pixel(a[0], a[1], a[2]),
            1004 => self.set_pixel(a[0], a[1], a[2], a[3]),
            1005 => self.fill(a[0], a[1]),
            1006 => self.copy(a[0]),
            1007 => self.resize(a[0], a[1], a[2], a[3]),
            1008 => {
                let [x, y, w, h] = words(bank, a[1], a[2])?;
                self.crop(a[0], x, y, w, h)
            }
            1009 => self.transform(a[0], a[1]),
            1010 => self.open(path(bank, a[0], a[1])?),
            1011 => self.save(a[0], path(bank, a[1], a[2])?, a[3]),
            1012 => self.length(a[0]),
            1013 => self.close(a[0]),
            1014 => self.status(a[0]),
            1015 => self.import_rgba(a[0], a[1], &bank[range(bank, a[2], a[3])?]),
            1016 => {
                let r = range(bank, a[2], a[3])?;
                self.read_rgba(a[0], coord(a[1])?, &mut bank[r])
            }
            1017 => {
                let r = range(bank, a[2], a[3])?;
                self.write_rgba(a[0], coord(a[1])?, &bank[r])
            }
            1018 => self.decode(&bank[range(bank, a[0], a[1])?]),
            1019 => {
                let r = range(bank, a[1], a[2])?;
                let encoded = self.encode(a[0], a[3])?;
                if encoded.len() > r.len() {
                    return Err(CAPACITY);
                }
                bank[r.start..r.start + encoded.len()].copy_from_slice(&encoded);
                Ok(encoded.len() as i64)
            }
            _ => Err(INVALID),
        })();
        Ok(result.unwrap_or_else(|e| e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::{BAD_HANDLE, CODEC, LIMIT};
    #[test]
    fn real_png_and_jpeg_codec_round_trip_and_limits() {
        let mut s = Images::default();
        let red = 0xff0000ff;
        let blue = 0x0000ffff;
        let first = s.create(2, 1, red).unwrap();
        s.set_pixel(first, 1, 0, blue).unwrap();
        let two = s.transform(first, 2).unwrap();
        assert_eq!((s.width(two).unwrap(), s.height(two).unwrap()), (1, 2));
        assert_eq!(s.pixel(two, 0, 1), Ok(blue));
        let cropped = s.crop(first, 1, 0, 1, 1).unwrap();
        assert_eq!(s.pixel(cropped, 0, 0), Ok(blue));
        assert_eq!(s.crop(first, i64::MAX, 0, 1, 1), Err(INVALID));
        assert_eq!(s.create(4097, 1, red), Err(LIMIT));
        assert_eq!(s.pixel(first, -1, 0), Err(INVALID));
        assert_eq!(s.set_pixel(first, 0, 0, -1), Err(INVALID));
        assert_eq!(s.pixel(first, 0, 0), Ok(red));
        let png = s.encode(first, 0).unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        let decoded = s.decode(&png).unwrap();
        assert_eq!(s.pixel(decoded, 1, 0), Ok(blue));
        let jpeg = s.encode(first, 95).unwrap();
        assert!(jpeg.starts_with(&[255, 216]));
        let decoded = s.decode(&jpeg).unwrap();
        assert_eq!(s.width(decoded), Ok(2));
        assert_eq!(s.decode(b"not an image"), Err(CODEC));
        let mut bank = vec![0; 64];
        assert_eq!(
            s.invoke(1019, [first, 0, 1, 0], &mut bank).unwrap(),
            CAPACITY
        );
        assert_eq!(bank, vec![0; 64]);
        assert_eq!(
            s.invoke(1017, [first, 0, 63, 2], &mut bank).unwrap(),
            INVALID
        );
        assert_eq!(s.pixel(first, 0, 0), Ok(red));
        let bytes = [1, 2, 3, 4, 5, 6, 7, 8];
        assert_eq!(s.write_rgba(first, 0, &bytes), Ok(8));
        assert_eq!(s.read_rgba(first, 0, &mut bank[..8]), Ok(8));
        assert_eq!(&bank[..8], &bytes);
        assert_eq!(s.close(first), Ok(0));
        assert_eq!(s.status(first), Err(BAD_HANDLE));
        assert_ne!(s.create(2, 1, red).unwrap(), first);
    }
}
