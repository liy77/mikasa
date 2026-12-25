// Shared imaging engine used by the Astra broker and the Rust transpiler.
// Resource handles are monotonic and bounded; coordinate checks precede all indexing.
use image::{
    codecs::{jpeg::JpegEncoder, png::PngEncoder},
    imageops::{self, FilterType},
    ExtendedColorType, ImageEncoder, ImageFormat, ImageReader, Rgba, RgbaImage,
};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{Cursor, Read, Write},
    path::Path,
    sync::{Mutex, OnceLock},
};

pub(crate) const INVALID: i64 = -3;
pub(crate) const BAD_HANDLE: i64 = -2;
pub(crate) const IO_ERROR: i64 = -5;
pub(crate) const CAPACITY: i64 = -6;
pub(crate) const LIMIT: i64 = -9;
pub(crate) const CODEC: i64 = -10;
const MAX_DIM: u32 = 4096;
const MAX_PIXELS: usize = 4096 * 4096;
const MAX_BYTES: usize = 128 * 1024 * 1024;
const MAX_INPUT: usize = 80 * 1024 * 1024;
const MAX_IMAGES: usize = 64;

#[derive(Default)]
pub(crate) struct Images {
    images: BTreeMap<i64, RgbaImage>,
    next: i64,
    used: usize,
}

fn dimensions(w: i64, h: i64) -> Result<(u32, u32, usize), i64> {
    let w = u32::try_from(w).map_err(|_| INVALID)?;
    let h = u32::try_from(h).map_err(|_| INVALID)?;
    if w == 0 || h == 0 {
        return Err(INVALID);
    }
    if w > MAX_DIM || h > MAX_DIM {
        return Err(LIMIT);
    }
    let pixels = (w as usize)
        .checked_mul(h as usize)
        .filter(|n| *n <= MAX_PIXELS)
        .ok_or(LIMIT)?;
    Ok((w, h, pixels * 4))
}
fn color(value: i64) -> Result<Rgba<u8>, i64> {
    let value = u32::try_from(value).map_err(|_| INVALID)?;
    Ok(Rgba(value.to_be_bytes()))
}
fn packed(value: &Rgba<u8>) -> i64 {
    i64::from(u32::from_be_bytes(value.0))
}
fn format(data: &[u8]) -> Result<ImageFormat, i64> {
    match image::guess_format(data) {
        Ok(f @ (ImageFormat::Png | ImageFormat::Jpeg)) => Ok(f),
        _ => Err(CODEC),
    }
}
fn codec_error(e: image::ImageError) -> i64 {
    if matches!(e, image::ImageError::Limits(_)) {
        LIMIT
    } else {
        CODEC
    }
}
fn checked_path(path: &Path) -> Result<(), i64> {
    let text = path.to_str().ok_or(INVALID)?;
    if text.is_empty() || text.len() > 4096 || text.contains('\0') {
        Err(INVALID)
    } else {
        Ok(())
    }
}

impl Images {
    fn reserve(&self, bytes: usize) -> Result<(), i64> {
        if self.images.len() >= MAX_IMAGES
            || self.used.checked_add(bytes).is_none_or(|n| n > MAX_BYTES)
        {
            Err(LIMIT)
        } else {
            Ok(())
        }
    }
    fn insert(&mut self, img: RgbaImage) -> Result<i64, i64> {
        let bytes = img.as_raw().len();
        self.reserve(bytes)?;
        let next = self.next.checked_add(1).ok_or(LIMIT)?;
        self.next = next;
        self.used += bytes;
        self.images.insert(next, img);
        Ok(next)
    }
    fn get(&self, id: i64) -> Result<&RgbaImage, i64> {
        self.images
            .get(&id)
            .ok_or(if id < 0 { id } else { BAD_HANDLE })
    }
    fn get_mut(&mut self, id: i64) -> Result<&mut RgbaImage, i64> {
        self.images
            .get_mut(&id)
            .ok_or(if id < 0 { id } else { BAD_HANDLE })
    }
    pub(crate) fn create(&mut self, w: i64, h: i64, rgba: i64) -> Result<i64, i64> {
        let (w, h, len) = dimensions(w, h)?;
        self.reserve(len)?;
        self.insert(RgbaImage::from_pixel(w, h, color(rgba)?))
    }
    pub(crate) fn import_rgba(&mut self, w: i64, h: i64, bytes: &[u8]) -> Result<i64, i64> {
        let (w, h, len) = dimensions(w, h)?;
        if len != bytes.len() {
            return Err(INVALID);
        }
        self.reserve(len)?;
        self.insert(RgbaImage::from_raw(w, h, bytes.to_vec()).ok_or(INVALID)?)
    }
    pub(crate) fn decode(&mut self, bytes: &[u8]) -> Result<i64, i64> {
        if bytes.len() > MAX_INPUT {
            return Err(LIMIT);
        }
        let f = format(bytes)?;
        let mut reader = ImageReader::with_format(Cursor::new(bytes), f);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(MAX_DIM);
        limits.max_image_height = Some(MAX_DIM);
        limits.max_alloc = Some(MAX_BYTES as u64);
        reader.limits(limits.clone());
        let (w, h) = reader.into_dimensions().map_err(codec_error)?;
        let (_, _, size) = dimensions(w as i64, h as i64)?;
        self.reserve(size)?;
        let mut reader = ImageReader::with_format(Cursor::new(bytes), f);
        reader.limits(limits);
        let img = reader.decode().map_err(codec_error)?.into_rgba8();
        self.insert(img)
    }
    pub(crate) fn open(&mut self, path: &Path) -> Result<i64, i64> {
        checked_path(path)?;
        // Reject devices/directories/pipes before opening a path. Recheck the opened file too.
        if !std::fs::metadata(path).map_err(|_| IO_ERROR)?.is_file() {
            return Err(INVALID);
        }
        let file = File::open(path).map_err(|_| IO_ERROR)?;
        let meta = file.metadata().map_err(|_| IO_ERROR)?;
        if !meta.is_file() {
            return Err(INVALID);
        }
        if meta.len() > MAX_INPUT as u64 {
            return Err(LIMIT);
        }
        let mut data = Vec::with_capacity(meta.len() as usize);
        file.take((MAX_INPUT + 1) as u64)
            .read_to_end(&mut data)
            .map_err(|_| IO_ERROR)?;
        self.decode(&data)
    }
    pub(crate) fn width(&self, id: i64) -> Result<i64, i64> {
        Ok(self.get(id)?.width().into())
    }
    pub(crate) fn height(&self, id: i64) -> Result<i64, i64> {
        Ok(self.get(id)?.height().into())
    }
    pub(crate) fn length(&self, id: i64) -> Result<i64, i64> {
        Ok(self.get(id)?.as_raw().len() as i64)
    }
    pub(crate) fn pixel(&self, id: i64, x: i64, y: i64) -> Result<i64, i64> {
        let x = u32::try_from(x).map_err(|_| INVALID)?;
        let y = u32::try_from(y).map_err(|_| INVALID)?;
        Ok(packed(
            self.get(id)?.get_pixel_checked(x, y).ok_or(INVALID)?,
        ))
    }
    pub(crate) fn set_pixel(&mut self, id: i64, x: i64, y: i64, rgba: i64) -> Result<i64, i64> {
        let x = u32::try_from(x).map_err(|_| INVALID)?;
        let y = u32::try_from(y).map_err(|_| INVALID)?;
        let p = self
            .get_mut(id)?
            .get_pixel_mut_checked(x, y)
            .ok_or(INVALID)?;
        *p = color(rgba)?;
        Ok(0)
    }
    pub(crate) fn fill(&mut self, id: i64, rgba: i64) -> Result<i64, i64> {
        let p = color(rgba)?;
        for pixel in self.get_mut(id)?.pixels_mut() {
            *pixel = p;
        }
        Ok(0)
    }
    pub(crate) fn copy(&mut self, id: i64) -> Result<i64, i64> {
        let img = self.get(id)?;
        self.reserve(img.as_raw().len())?;
        self.insert(img.clone())
    }
    pub(crate) fn resize(&mut self, id: i64, w: i64, h: i64, filter: i64) -> Result<i64, i64> {
        let (w, h, len) = dimensions(w, h)?;
        let filter = match filter {
            0 => FilterType::Nearest,
            1 => FilterType::Triangle,
            2 => FilterType::CatmullRom,
            3 => FilterType::Gaussian,
            4 => FilterType::Lanczos3,
            _ => return Err(INVALID),
        };
        let img = self.get(id)?;
        self.reserve(len)?;
        self.insert(imageops::resize(img, w, h, filter))
    }
    pub(crate) fn crop(&mut self, id: i64, x: i64, y: i64, w: i64, h: i64) -> Result<i64, i64> {
        let (w, h, len) = dimensions(w, h)?;
        let x = u32::try_from(x).map_err(|_| INVALID)?;
        let y = u32::try_from(y).map_err(|_| INVALID)?;
        let img = self.get(id)?;
        if x.checked_add(w).is_none_or(|right| right > img.width())
            || y.checked_add(h).is_none_or(|bottom| bottom > img.height())
        {
            return Err(INVALID);
        }
        self.reserve(len)?;
        self.insert(imageops::crop_imm(img, x, y, w, h).to_image())
    }
    pub(crate) fn transform(&mut self, id: i64, op: i64) -> Result<i64, i64> {
        let img = self.get(id)?;
        self.reserve(img.as_raw().len())?;
        let result = match op {
            0 => imageops::flip_horizontal(img),
            1 => imageops::flip_vertical(img),
            2 => imageops::rotate90(img),
            3 => imageops::rotate180(img),
            4 => imageops::rotate270(img),
            5 | 6 => {
                let mut out = img.clone();
                for p in out.pixels_mut() {
                    let [r, g, b, a] = p.0;
                    p.0 = if op == 5 {
                        // Integer BT.601 luma; alpha is untouched.
                        let l = ((77u32 * r as u32 + 150u32 * g as u32 + 29u32 * b as u32 + 128)
                            >> 8) as u8;
                        [l, l, l, a]
                    } else {
                        [255 - r, 255 - g, 255 - b, a]
                    };
                }
                out
            }
            _ => return Err(INVALID),
        };
        self.insert(result)
    }
    pub(crate) fn read_rgba(&self, id: i64, offset: usize, out: &mut [u8]) -> Result<i64, i64> {
        let img = self.get(id)?;
        let end = offset
            .checked_add(out.len())
            .filter(|&end| end <= img.as_raw().len())
            .ok_or(INVALID)?;
        out.copy_from_slice(&img.as_raw()[offset..end]);
        Ok(out.len() as i64)
    }
    pub(crate) fn write_rgba(&mut self, id: i64, offset: usize, bytes: &[u8]) -> Result<i64, i64> {
        let img = self.get_mut(id)?;
        let end = offset
            .checked_add(bytes.len())
            .filter(|&end| end <= img.as_raw().len())
            .ok_or(INVALID)?;
        let raw: &mut [u8] = img.as_mut();
        raw[offset..end].copy_from_slice(bytes);
        Ok(bytes.len() as i64)
    }
    pub(crate) fn encode(&self, id: i64, format: i64) -> Result<Vec<u8>, i64> {
        let img = self.get(id)?;
        let mut out = Vec::new();
        if format == 0 {
            PngEncoder::new(&mut out)
                .write_image(
                    img.as_raw(),
                    img.width(),
                    img.height(),
                    ExtendedColorType::Rgba8,
                )
                .map_err(codec_error)?;
        } else if (1..=100).contains(&format) {
            let mut rgb = Vec::with_capacity(img.as_raw().len() / 4 * 3);
            for p in img.pixels() {
                rgb.extend_from_slice(&p.0[..3]);
            }
            JpegEncoder::new_with_quality(&mut out, format as u8)
                .encode(&rgb, img.width(), img.height(), ExtendedColorType::Rgb8)
                .map_err(codec_error)?;
        } else {
            return Err(INVALID);
        }
        if out.len() > MAX_INPUT {
            return Err(LIMIT);
        }
        Ok(out)
    }
    pub(crate) fn save(&self, id: i64, path: &Path, format: i64) -> Result<i64, i64> {
        checked_path(path)?;
        match std::fs::metadata(path) {
            Ok(meta) if !meta.is_file() => return Err(INVALID),
            Ok(_) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(_) => return Err(IO_ERROR),
        }
        let bytes = self.encode(id, format)?;
        // Encode first, so parameter or codec errors never truncate an existing file.
        let mut file = File::create(path).map_err(|_| IO_ERROR)?;
        file.write_all(&bytes).map_err(|_| IO_ERROR)?;
        file.flush().map_err(|_| IO_ERROR)?;
        Ok(0)
    }
    pub(crate) fn close(&mut self, id: i64) -> Result<i64, i64> {
        self.get(id)?;
        let img = self.images.remove(&id).ok_or(BAD_HANDLE)?;
        self.used -= img.as_raw().len();
        Ok(0)
    }
    pub(crate) fn status(&self, id: i64) -> Result<i64, i64> {
        self.get(id)?;
        Ok(0)
    }
}

fn state() -> &'static Mutex<Images> {
    static IMAGES: OnceLock<Mutex<Images>> = OnceLock::new();
    IMAGES.get_or_init(|| Mutex::new(Images::default()))
}
fn access(f: impl FnOnce(&mut Images) -> Result<i64, i64>) -> i64 {
    match state().lock() {
        Ok(mut images) => f(&mut images).unwrap_or_else(|e| e),
        Err(_) => IO_ERROR,
    }
}

/// Copyable managed image token; closing it invalidates every alias.
/// The host registry is bounded and never reuses a closed ID.
#[derive(Debug, Clone, Copy)]
pub struct Image {
    handle: i64,
}

#[allow(non_snake_case)]
impl Image {
    fn from_handle(handle: i64) -> Self {
        Self { handle }
    }
    pub fn create(width: i64, height: i64, rgba: i64) -> Self {
        Self::from_handle(access(|s| s.create(width, height, rgba)))
    }
    pub fn open(path: impl AsRef<Path>) -> Self {
        Self::from_handle(access(|s| s.open(path.as_ref())))
    }
    pub fn status(&self) -> i64 {
        access(|s| s.status(self.handle))
    }
    pub fn valid(&self) -> bool {
        self.status() == 0
    }
    pub fn width(&self) -> i64 {
        access(|s| s.width(self.handle))
    }
    pub fn height(&self) -> i64 {
        access(|s| s.height(self.handle))
    }
    pub fn byteLength(&self) -> i64 {
        access(|s| s.length(self.handle))
    }
    pub fn getPixel(&self, x: i64, y: i64) -> i64 {
        access(|s| s.pixel(self.handle, x, y))
    }
    pub fn setPixel(&self, x: i64, y: i64, rgba: i64) -> i64 {
        access(|s| s.set_pixel(self.handle, x, y, rgba))
    }
    pub fn fill(&self, rgba: i64) -> i64 {
        access(|s| s.fill(self.handle, rgba))
    }
    pub fn copy(&self) -> Self {
        Self::from_handle(access(|s| s.copy(self.handle)))
    }
    pub fn resize(&self, width: i64, height: i64, filter: i64) -> Self {
        Self::from_handle(access(|s| s.resize(self.handle, width, height, filter)))
    }
    pub fn crop(&self, x: i64, y: i64, width: i64, height: i64) -> Self {
        Self::from_handle(access(|s| s.crop(self.handle, x, y, width, height)))
    }
    fn transform(&self, op: i64) -> Self {
        Self::from_handle(access(|s| s.transform(self.handle, op)))
    }
    pub fn flipHorizontal(&self) -> Self {
        self.transform(0)
    }
    pub fn flipVertical(&self) -> Self {
        self.transform(1)
    }
    pub fn rotate90(&self) -> Self {
        self.transform(2)
    }
    pub fn rotate180(&self) -> Self {
        self.transform(3)
    }
    pub fn rotate270(&self) -> Self {
        self.transform(4)
    }
    pub fn grayscale(&self) -> Self {
        self.transform(5)
    }
    pub fn invert(&self) -> Self {
        self.transform(6)
    }
    pub fn savePng(&self, path: impl AsRef<Path>) -> i64 {
        access(|s| s.save(self.handle, path.as_ref(), 0))
    }
    pub fn saveJpeg(&self, path: impl AsRef<Path>, quality: i64) -> i64 {
        if !(1..=100).contains(&quality) {
            return INVALID;
        }
        access(|s| s.save(self.handle, path.as_ref(), quality))
    }
    pub fn close(&self) -> i64 {
        access(|s| s.close(self.handle))
    }
}
