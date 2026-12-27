// Thin bounded bank adapter for shared @image engine.
#[allow(dead_code)]
#[path = "../../../../std/native_image.rs"]
mod engine;

use engine::{ImageOptions, Images, CAPACITY, INVALID};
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
    for (v, b) in out.iter_mut().zip(bytes.as_chunks::<8>().0) {
        *v = i64::from_le_bytes(*b);
    }
    Ok(out)
}

fn option_words(bank: &[u8], offset: i64, count: i64) -> Result<([i64; 2], ImageOptions), i64> {
    if count != 48 {
        return Err(INVALID);
    }
    let bytes = &bank[range(bank, offset, count)?];
    let mut words = [0i64; 6];
    for (v, b) in words.iter_mut().zip(bytes.as_chunks::<8>().0) {
        *v = i64::from_le_bytes(*b)
    }
    Ok((
        [words[0], words[1]],
        ImageOptions {
            format: words[2],
            a: words[3],
            b: words[4],
            c: words[5],
        },
    ))
}

fn bitmap_words<const N: usize>(bank: &[u8], offset: i64, count: i64) -> Result<[i64; N], i64> {
    if count != (N * 8) as i64 {
        return Err(INVALID);
    }
    let bytes = &bank[range(bank, offset, count)?];
    let mut out = [0; N];
    for (v, b) in out.iter_mut().zip(bytes.as_chunks::<8>().0) {
        *v = i64::from_le_bytes(*b)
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
            1226 => self.open_fit(path(bank, a[0], a[1])?, a[2]),
            1210 => self.blur(a[0], a[1]),
            1211 => self.gaussian(a[0], f64::from_bits(a[1] as u64)),
            1212 => self.rotate(a[0], f64::from_bits(a[1] as u64), a[2], a[3]),
            1213 => {
                let [other, x, y, opacity] = words(bank, a[1], a[2])?;
                self.composite(a[0], other, x, y, f64::from_bits(opacity as u64))
            }
            1214 => self.mask(a[0], a[1], a[2], a[3], false),
            1215 => self.mask(a[0], a[1], a[2], a[3], true),
            1216..=1218 => self.adjust(a[0], op - 1216, f64::from_bits(a[1] as u64)),
            1219 => self.sepia(a[0]),
            1220 => self.threshold(a[0], a[1]),
            1221 => self.pixelate(a[0], a[1]),
            1222 => self.sharpen(a[0], f64::from_bits(a[1] as u64)),
            1223 => self.tint(a[0], a[1], f64::from_bits(a[2] as u64)),
            1224 => {
                let [w, h, filter, fill] = words(bank, a[1], a[2])?;
                self.contain(a[0], w, h, filter, fill)
            }
            1225 => self.cover(a[0], a[1], a[2], a[3]),
            1490 => {
                let ([offset, len], options) = option_words(bank, a[1], a[2])?;
                self.save_with(a[0], path(bank, offset, len)?, options)
            }
            1491 => {
                let ([offset, len], options) = option_words(bank, a[1], a[2])?;
                let r = range(bank, offset, len)?;
                let encoded = self.encode_with(a[0], options)?;
                if encoded.len() > r.len() {
                    return Err(CAPACITY);
                }
                bank[r.start..r.start + encoded.len()].copy_from_slice(&encoded);
                Ok(encoded.len() as i64)
            }
            1492 => {
                if a[3] != 72 {
                    return Err(INVALID);
                }
                let r = range(bank, a[2], a[3])?;
                let info = engine::inspect_path(path(bank, a[0], a[1])?)?;
                for (slot, value) in bank[r].as_chunks_mut::<8>().0.iter_mut().zip(info.words()) {
                    slot.copy_from_slice(&value.to_le_bytes());
                }
                Ok(0)
            }
            1493 => self.render_svg(
                std::str::from_utf8(&bank[range(bank, a[0], a[1])?]).map_err(|_| INVALID)?,
                a[2],
                a[3],
            ),
            1494 => self.open_svg(path(bank, a[0], a[1])?, a[2], a[3]),
            1495 => {
                let [x, y, w, h, rgba] = bitmap_words(bank, a[1], a[2])?;
                self.bitmap_fill_rect(a[0], x, y, w, h, rgba)
            }
            1496 => {
                let [source, sx, sy, w, h, dx, dy] = bitmap_words(bank, a[1], a[2])?;
                self.bitmap_blit_rect(a[0], source, [sx, sy, w, h, dx, dy])
            }
            1497 => {
                let [w, h, stride, format, offset, len] = bitmap_words(bank, a[0], a[1])?;
                self.bitmap_import(w, h, stride, format, &bank[range(bank, offset, len)?])
            }
            1498 => {
                let [offset, len, stride, format] = bitmap_words(bank, a[1], a[2])?;
                let r = range(bank, offset, len)?;
                self.bitmap_read(a[0], stride, format, &mut bank[r])
            }
            1499 => {
                let [offset, len, stride, format] = bitmap_words(bank, a[1], a[2])?;
                self.bitmap_write(a[0], stride, format, &bank[range(bank, offset, len)?])
            }
            1550 if a[2] == 0 && a[3] == 0 => self.gamma(a[0], f64::from_bits(a[1] as u64)),
            1551 if a[3] == 0 => self.levels(a[0], a[1], a[2]),
            1552 if a[2] == 0 && a[3] == 0 => self.channel(a[0], a[1]),
            1553 if a[1..] == [0, 0, 0] => self.equalize_rgb(a[0]),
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
    #[test]
    fn advanced_filters_preserve_alpha_and_real_codec_bytes() {
        let mut s = Images::default();
        let red = 0xff0000ff;
        let strip = s.create(3, 1, 0x0000ff00).unwrap();
        s.set_pixel(strip, 1, 0, red).unwrap();
        s.set_pixel(strip, 2, 0, 0x00ff0000).unwrap();
        let blurred = s.blur(strip, 1).unwrap();
        for x in 0..3 {
            assert_eq!(s.pixel(blurred, x, 0), Ok(0xff000055));
        }
        let gauss = s.gaussian(strip, 1.0).unwrap();
        let p = s.pixel(gauss, 1, 0).unwrap() as u32;
        assert_eq!(p >> 8, 0xff0000);
        assert!((1..255).contains(&(p & 255)));
        let diagonal = s.rotate(strip, 45.0, 0, 0x00ff00ff).unwrap();
        assert_eq!((s.width(diagonal), s.height(diagonal)), (Ok(3), Ok(3)));
        assert_eq!(s.pixel(diagonal, 1, 1), Ok(red));
        assert_eq!(s.pixel(diagonal, 2, 0), Ok(0x00ff00ff));
        let smooth = s.rotate(strip, 45.0, 1, 0).unwrap();
        for y in 0..3 {
            for x in 0..3 {
                let p = s.pixel(smooth, x, y).unwrap() as u32;
                if p & 255 != 0 {
                    assert_eq!(p >> 8, 0xff0000);
                }
            }
        }
        let exact = s.rotate(strip, 450.0, 1, 0).unwrap();
        assert_eq!(
            (s.width(exact), s.height(exact), s.pixel(exact, 0, 1)),
            (Ok(1), Ok(3), Ok(red))
        );

        let base = s.create(2, 1, 0x0000ffff).unwrap();
        let half = s.create(1, 1, 0xff000080).unwrap();
        let composed = s.composite(base, half, 0, 0, 1.0).unwrap();
        assert_eq!(s.pixel(composed, 0, 0), Ok(0x80007fff));
        let opacity = s.composite(base, half, 0, 0, 0.5).unwrap();
        assert_eq!(s.pixel(opacity, 0, 0), Ok(0x4000bfff));
        let far = s.composite(base, half, i64::MIN, i64::MAX, 1.0).unwrap();
        assert_eq!(s.pixel(far, 0, 0), Ok(0x0000ffff));
        let transparent = s.create(1, 1, 0).unwrap();
        let over = s.composite(transparent, half, 0, 0, 1.0).unwrap();
        assert_eq!(s.pixel(over, 0, 0), Ok(0xff000080));
        let mask = s.create(2, 1, 0xffffff80).unwrap();
        s.set_pixel(mask, 1, 0, 0x000000ff).unwrap();
        let masked = s.mask(base, mask, 0, 0, false).unwrap();
        assert_eq!(s.pixel(masked, 0, 0), Ok(0x0000ff80));
        assert_eq!(s.pixel(masked, 1, 0), Ok(0x0000ff00));
        let alpha = s.mask(base, mask, 0, 0, true).unwrap();
        assert_eq!(s.pixel(alpha, 1, 0), Ok(0x0000ffff));
        assert_eq!(s.pixel(base, 0, 0), Ok(0x0000ffff));

        let fit = s.contain(base, 4, 4, 0, 0x00ff00ff).unwrap();
        assert_eq!((s.width(fit), s.height(fit)), (Ok(4), Ok(4)));
        assert_eq!(s.pixel(fit, 0, 0), Ok(0x00ff00ff));
        assert_eq!(s.pixel(fit, 0, 1), Ok(0x0000ffff));
        let cover = s.cover(base, 1, 3, 0).unwrap();
        assert_eq!(s.pixel(cover, 0, 2), Ok(0x0000ffff));
        let pixelated = s.pixelate(strip, 3).unwrap();
        assert_eq!(s.pixel(pixelated, 0, 0), Ok(0xff000055));

        let line = s.create(3, 1, 0x404040ff).unwrap();
        s.set_pixel(line, 1, 0, 0x808080ff).unwrap();
        let sharp = s.sharpen(line, 1.0).unwrap();
        assert_eq!(s.pixel(sharp, 1, 0), Ok(0xffffffff));
        assert_eq!(s.pixel(sharp, 0, 0), Ok(0x000000ff));
        assert_eq!(s.rotate(strip, f64::NAN, 1, 0), Err(INVALID));
        assert_eq!(s.composite(base, half, 0, 0, f64::INFINITY), Err(INVALID));
        assert_eq!(s.gaussian(strip, -1.0), Err(INVALID));
        assert_eq!(s.blur(strip, 65), Err(INVALID));
        assert_eq!(s.adjust(strip, 1, 1.01), Err(INVALID));
        assert_eq!(s.tint(strip, -1, 0.5), Err(INVALID));
        assert_eq!(s.cover(strip, 4097, 1, 0), Err(LIMIT));

        let bmp = s.encode(half, 101).unwrap();
        assert!(bmp.starts_with(b"BM"));
        let decoded = s.decode(&bmp).unwrap();
        assert_eq!(s.pixel(decoded, 0, 0), Ok(0xff000080));
        let webp = s.encode(half, 102).unwrap();
        assert!(webp.starts_with(b"RIFF") && &webp[8..12] == b"WEBP");
        let decoded = s.decode(&webp).unwrap();
        assert_eq!(s.pixel(decoded, 0, 0), Ok(0xff000080));
        let gif = s.encode(base, 103).unwrap();
        assert!(gif.starts_with(b"GIF"));
        let decoded = s.decode(&gif).unwrap();
        assert_eq!(s.pixel(decoded, 0, 0), Ok(0x0000ffff));
    }
    #[test]
    fn typed_codec_settings_and_safe_svg_are_real() {
        use engine::{ImageOptions, LIMIT};
        let mut state = Images::default();
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="4"><rect width="4" height="4" fill="#ff0000" fill-opacity="0.5"/></svg>"##;
        let id = state.render_svg(svg, 8, 4).unwrap();
        assert_eq!(state.pixel(id, 1, 1), Ok(0xff000080));
        assert_eq!(state.pixel(id, 6, 1), Ok(0));
        let png = state
            .encode_with(id, ImageOptions::png(9, 5, true))
            .unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(png[25], 6);
        let round = state.decode(&png).unwrap();
        assert_eq!(state.pixel(round, 1, 1), Ok(0xff000080));
        let rgb = state
            .encode_with(id, ImageOptions::png(0, 1, false))
            .unwrap();
        assert_eq!(rgb[25], 2);
        // Parse SOF marker to confirm the encoder actually emitted progressive
        // or baseline JPEG with the requested Y sampling factors.
        fn sof(bytes: &[u8]) -> (u8, u8) {
            let mut p = 2;
            while p + 4 < bytes.len() {
                assert_eq!(bytes[p], 0xff);
                let m = bytes[p + 1];
                let n = u16::from_be_bytes([bytes[p + 2], bytes[p + 3]]) as usize;
                if matches!(m, 0xc0 | 0xc2) {
                    return (m, bytes[p + 11]);
                }
                p += 2 + n;
            }
            panic!("JPEG frame header missing")
        }
        for (progressive, sampling, expected) in [
            (false, 0, (0xc0, 0x11)),
            (true, 1, (0xc2, 0x21)),
            (true, 2, (0xc2, 0x22)),
        ] {
            let bytes = state
                .encode_with(id, ImageOptions::jpeg(90, progressive, sampling))
                .unwrap();
            assert_eq!(sof(&bytes), expected);
            let decoded = state.decode(&bytes).unwrap();
            assert_eq!(state.width(decoded), Ok(8));
            assert_eq!(state.height(decoded), Ok(4));
        }
        for (options, signature) in [
            (ImageOptions::tiff(), &b"II"[..]),
            (ImageOptions::qoi(), &b"qoif"[..]),
            (ImageOptions::webp_lossless(), &b"RIFF"[..]),
        ] {
            let bytes = state.encode_with(id, options).unwrap();
            assert!(bytes.starts_with(signature));
            let decoded = state.decode(&bytes).unwrap();
            assert_eq!(state.pixel(decoded, 1, 1), Ok(0xff000080));
            assert_eq!(state.pixel(decoded, 6, 1), Ok(0));
        }
        assert_eq!(
            state.encode_with(id, ImageOptions::jpeg(0, false, 0)),
            Err(INVALID)
        );
        assert_eq!(
            state.encode_with(id, ImageOptions::png(10, 0, true)),
            Err(INVALID)
        );
        assert_eq!(state.render_svg(svg, 4097, 1), Err(LIMIT));
        assert_eq!(state.render_svg(svg, 4096, 4096), Err(LIMIT));
        for input in [
            r#"<svg width="8" height="4"><image href="https://example.invalid/a.png"/></svg>"#,
            r#"<svg width="8" height="4" xmlns:xlink="http://www.w3.org/1999/xlink"><image xlink:href="file:///etc/passwd"/></svg>"#,
            r#"<svg width="8" height="4"><image href="data:image/png;base64,AAAA"/></svg>"#,
            r#"<svg width="8" height="4"><rect fill="url(file:///etc/passwd)" width="4" height="4"/></svg>"#,
            r#"<!DOCTYPE svg SYSTEM "file:///etc/passwd"><svg width="8" height="4"/>"#,
            r#"<?xml-stylesheet href="https://example.invalid/css"?><svg width="8" height="4"/>"#,
            r#"<svg width="8" height="4"><style>@import 'bad';</style></svg>"#,
        ] {
            assert!(state.render_svg(input, 8, 4).is_err());
        }
        let temp = std::env::temp_dir().join(format!(
            "mikasa-image-codec-info-{}.png",
            std::process::id()
        ));
        state
            .save_with(id, &temp, ImageOptions::png(6, 0, true))
            .unwrap();
        let info = engine::inspect_path(&temp).unwrap();
        assert!(info.ok() && info.has_alpha());
        assert_eq!(
            (
                info.width(),
                info.height(),
                info.format(),
                info.channel_count(),
                info.bits_per_pixel()
            ),
            (8, 4, 1, 4, 32)
        );
        assert!(info.encoded_bytes() > 0);
        std::fs::remove_file(temp).unwrap();
    }
}
