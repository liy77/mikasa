// Shared imaging engine used by the Astra broker and the Rust transpiler.
// Resource handles are monotonic and bounded; coordinate checks precede all indexing.
use image::{
    codecs::{
        bmp::BmpEncoder,
        gif::GifEncoder,
        jpeg::JpegEncoder,
        png::{CompressionType as PngCompression, FilterType as PngFilterType, PngEncoder},
        qoi::QoiEncoder,
        tiff::TiffEncoder,
        webp::WebPEncoder,
    },
    imageops::{self, FilterType},
    ExtendedColorType, ImageDecoder, ImageEncoder, ImageFormat, ImageReader, Rgba, RgbaImage,
};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{Cursor, Read, Seek, SeekFrom, Write},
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
/// Limits of a picture that is only read to make a smaller one (see `open_fit`).
const MAX_SOURCE_DIM: u32 = 20_000;
const MAX_SOURCE_BYTES: u64 = 900 * 1024 * 1024;

// Bound encoded output before growth, including seekable TIFF writes.
// Codec scratch allocations remain subject to the codec and image dimensions,
// not a separate whole-process memory quota.
struct CappedOutput {
    inner: Cursor<Vec<u8>>,
    limit: usize,
    limited: bool,
}
impl CappedOutput {
    fn new(limit: usize) -> Self {
        Self {
            inner: Cursor::new(Vec::new()),
            limit,
            limited: false,
        }
    }
    fn finish(self, result: Result<(), i64>) -> Result<Vec<u8>, i64> {
        if self.limited {
            return Err(LIMIT);
        }
        result?;
        Ok(self.inner.into_inner())
    }
    fn too_large(&mut self) -> std::io::Error {
        self.limited = true;
        std::io::Error::other("image encoded output exceeds limit")
    }
}
impl Write for CappedOutput {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let Some(end) = usize::try_from(self.inner.position())
            .ok()
            .and_then(|n| n.checked_add(buf.len()))
            .filter(|n| *n <= self.limit)
        else {
            return Err(self.too_large());
        };
        let backing = self.inner.get_mut();
        if end > backing.capacity() {
            let target = end
                .max(backing.capacity().saturating_mul(2))
                .max(4096)
                .min(self.limit);
            if backing.try_reserve_exact(target - backing.len()).is_err() {
                return Err(self.too_large());
            }
        }
        self.inner.write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}
impl Seek for CappedOutput {
    fn seek(&mut self, from: SeekFrom) -> std::io::Result<u64> {
        let position = match from {
            SeekFrom::Start(n) => i128::from(n),
            SeekFrom::Current(n) => i128::from(self.inner.position()) + i128::from(n),
            SeekFrom::End(n) => self.inner.get_ref().len() as i128 + i128::from(n),
        };
        if position < 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "negative image output seek",
            ));
        }
        if position > self.limit as i128 {
            return Err(self.too_large());
        }
        self.inner.set_position(position as u64);
        Ok(position as u64)
    }
}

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

/// Pixel layout codes for byte-buffer import/export. Internal bitmaps are
/// always top-down, tightly packed straight-alpha RGBA8, never packed BMP files.
pub struct BitmapFormat;
impl BitmapFormat {
    pub fn rgba8() -> i64 {
        1
    }
    pub fn bgra8() -> i64 {
        2
    }
    pub fn rgb24() -> i64 {
        3
    }
    pub fn gray8() -> i64 {
        4
    }
    #[allow(non_snake_case)]
    pub fn bytes_per_pixel(format: i64) -> i64 {
        bitmap_bpp(format).map_or(INVALID, |n| n as i64)
    }
}
fn bitmap_bpp(format: i64) -> Result<usize, i64> {
    match format {
        1 | 2 => Ok(4),
        3 => Ok(3),
        4 => Ok(1),
        _ => Err(INVALID),
    }
}
fn bitmap_layout(
    width: u32,
    height: u32,
    stride: i64,
    format: i64,
) -> Result<(usize, usize, usize), i64> {
    let bpp = bitmap_bpp(format)?;
    let stride = usize::try_from(stride).map_err(|_| INVALID)?;
    let used_row = (width as usize).checked_mul(bpp).ok_or(LIMIT)?;
    if stride < used_row {
        return Err(INVALID);
    }
    let bytes = stride
        .checked_mul(height as usize)
        .filter(|n| *n <= MAX_INPUT)
        .ok_or(LIMIT)?;
    Ok((stride, bpp, bytes))
}
fn bitmap_rect(
    image: &RgbaImage,
    x: i64,
    y: i64,
    w: i64,
    h: i64,
) -> Result<(usize, usize, usize, usize), i64> {
    let x = usize::try_from(x).map_err(|_| INVALID)?;
    let y = usize::try_from(y).map_err(|_| INVALID)?;
    let w = usize::try_from(w).map_err(|_| INVALID)?;
    let h = usize::try_from(h).map_err(|_| INVALID)?;
    if w == 0
        || h == 0
        || x.checked_add(w).is_none_or(|n| n > image.width() as usize)
        || y.checked_add(h).is_none_or(|n| n > image.height() as usize)
    {
        return Err(INVALID);
    }
    Ok((x, y, w, h))
}
fn bitmap_write_rows(image: &mut RgbaImage, source: &[u8], stride: usize, bpp: usize, format: i64) {
    let width = image.width() as usize;
    let raw: &mut [u8] = image.as_mut();
    for (row, in_row) in raw
        .chunks_exact_mut(width * 4)
        .zip(source.chunks_exact(stride))
    {
        let pixels = &in_row[..width * bpp];
        if format == 1 {
            row.copy_from_slice(pixels);
            continue;
        }
        for (out, pixel) in row
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(pixels.chunks_exact(bpp))
        {
            match format {
                2 => out.copy_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]),
                3 => out.copy_from_slice(&[pixel[0], pixel[1], pixel[2], 255]),
                4 => out.copy_from_slice(&[pixel[0], pixel[0], pixel[0], 255]),
                _ => unreachable!("validated layout"),
            }
        }
    }
}
fn bitmap_read_rows(image: &RgbaImage, output: &mut [u8], stride: usize, bpp: usize, format: i64) {
    let width = image.width() as usize;
    for (row, out_row) in image
        .as_raw()
        .chunks_exact(width * 4)
        .zip(output.chunks_exact_mut(stride))
    {
        out_row.fill(0); // deterministic zero row padding, never expose unused bytes
        let pixels = &mut out_row[..width * bpp];
        if format == 1 {
            pixels.copy_from_slice(row);
            continue;
        }
        for (rgba, pixel) in row
            .as_chunks::<4>()
            .0
            .iter()
            .zip(pixels.chunks_exact_mut(bpp))
        {
            match format {
                2 => pixel.copy_from_slice(&[rgba[2], rgba[1], rgba[0], rgba[3]]),
                3 => pixel.copy_from_slice(&rgba[..3]),
                4 => pixel[0] = luma([rgba[0], rgba[1], rgba[2], rgba[3]]),
                _ => unreachable!("validated layout"),
            }
        }
    }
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
        Ok(
            f @ (ImageFormat::Png
            | ImageFormat::Jpeg
            | ImageFormat::Bmp
            | ImageFormat::WebP
            | ImageFormat::Gif
            | ImageFormat::Tiff
            | ImageFormat::Qoi),
        ) => Ok(f),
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

// Portable checked encoding descriptor. Fields are deliberately scalar so
// managed VM/AOT/JIT and generated Rust use the exact same codec settings.
#[derive(Clone, Copy)]
pub struct ImageOptions {
    pub format: i64,
    pub a: i64,
    pub b: i64,
    pub c: i64,
}
impl ImageOptions {
    pub fn png(level: i64, filter: i64, alpha: bool) -> Self {
        Self {
            format: 1,
            a: level,
            b: filter,
            c: i64::from(alpha),
        }
    }
    pub fn jpeg(quality: i64, progressive: bool, sampling: i64) -> Self {
        Self {
            format: 2,
            a: quality,
            b: i64::from(progressive),
            c: sampling,
        }
    }
    #[allow(non_snake_case)]
    pub fn webp_lossless() -> Self {
        Self {
            format: 3,
            a: 0,
            b: 0,
            c: 0,
        }
    }
    pub fn bmp() -> Self {
        Self {
            format: 4,
            a: 0,
            b: 0,
            c: 0,
        }
    }
    pub fn gif() -> Self {
        Self {
            format: 5,
            a: 0,
            b: 0,
            c: 0,
        }
    }
    pub fn tiff() -> Self {
        Self {
            format: 7,
            a: 0,
            b: 0,
            c: 0,
        }
    }
    pub fn qoi() -> Self {
        Self {
            format: 8,
            a: 0,
            b: 0,
            c: 0,
        }
    }
}
pub struct ImageFormatId;
impl ImageFormatId {
    pub fn png() -> i64 {
        1
    }
    pub fn jpeg() -> i64 {
        2
    }
    pub fn webp() -> i64 {
        3
    }
    pub fn bmp() -> i64 {
        4
    }
    pub fn gif() -> i64 {
        5
    }
    pub fn svg() -> i64 {
        6
    }
    pub fn tiff() -> i64 {
        7
    }
    pub fn qoi() -> i64 {
        8
    }
}
pub struct PngFilter;
impl PngFilter {
    pub fn adaptive() -> i64 {
        0
    }
    pub fn none() -> i64 {
        1
    }
    pub fn sub() -> i64 {
        2
    }
    pub fn up() -> i64 {
        3
    }
    pub fn average() -> i64 {
        4
    }
    pub fn paeth() -> i64 {
        5
    }
}
pub struct JpegSampling;
impl JpegSampling {
    pub fn s444() -> i64 {
        0
    }
    pub fn s422() -> i64 {
        1
    }
    pub fn s420() -> i64 {
        2
    }
}
const MAX_SVG_BYTES: usize = 256 * 1024;
const MAX_SVG_NODES: usize = 4096;
const MAX_SVG_DEPTH: usize = 48;
const MAX_SVG_PIXELS: usize = 4 * 1024 * 1024;
const MAX_SVG_ISOLATION: usize = 3;

// Only static vector geometry in an SVG document. No DTD, stylesheet,
// scripts, text/fonts, HTML, images, external hrefs or filters. Resvg has
// no raster-image/font/svgz features enabled; no filesystem resolver is used.
fn svg_tree(source: &str) -> Result<resvg::usvg::Tree, i64> {
    use quick_xml::{events::Event, Reader};
    if source.len() > MAX_SVG_BYTES {
        return Err(LIMIT);
    }
    if source.contains('\0') {
        return Err(INVALID);
    }
    let mut reader = Reader::from_str(source);
    let mut depth = 0usize;
    let mut count = 0usize;
    let mut root = false;
    loop {
        let event = reader.read_event().map_err(|_| CODEC)?;
        let start = match &event {
            Event::Start(e) | Event::Empty(e) => Some(e),
            _ => None,
        };
        if let Some(e) = start {
            count += 1;
            if count > MAX_SVG_NODES {
                return Err(LIMIT);
            }
            let tag = e.local_name();
            let tag = std::str::from_utf8(tag.as_ref()).map_err(|_| CODEC)?;
            if !root {
                if tag != "svg" {
                    return Err(CODEC);
                }
                root = true;
            }
            if matches!(
                tag,
                "script"
                    | "style"
                    | "image"
                    | "feImage"
                    | "foreignObject"
                    | "text"
                    | "tspan"
                    | "textPath"
                    | "filter"
                    | "mask"
                    | "pattern"
                    | "use"
                    | "marker"
            ) || tag.starts_with("fe")
            {
                return Err(INVALID);
            }
            let mut attr_count = 0;
            for attr in e.attributes().with_checks(true) {
                let attr = attr.map_err(|_| CODEC)?;
                attr_count += 1;
                if attr_count > 64 {
                    return Err(LIMIT);
                }
                let key = attr.key.local_name();
                let key = std::str::from_utf8(key.as_ref()).map_err(|_| CODEC)?;
                let value = attr
                    .decoded_and_normalized_value(
                        quick_xml::XmlVersion::Implicit1_0,
                        reader.decoder(),
                    )
                    .map_err(|_| CODEC)?;
                if key.starts_with("on") || matches!(key, "src" | "style" | "mask") {
                    return Err(INVALID);
                }
                if key == "href"
                    && !(value.starts_with('#')
                        && value.len() > 1
                        && value.bytes().all(|c| !c.is_ascii_whitespace()))
                {
                    return Err(INVALID);
                }
                // Presentation attributes can reference only local definitions.
                let lower = value.to_ascii_lowercase();
                if lower.contains("url(")
                    && !(lower.starts_with("url(#")
                        && lower.ends_with(')')
                        && !lower[5..lower.len() - 1].contains(['(', ')', ' ', '\t', '\n', '\r']))
                {
                    return Err(INVALID);
                }
            }
        }
        match event {
            Event::Start(_) => {
                depth += 1;
                if depth > MAX_SVG_DEPTH {
                    return Err(LIMIT);
                }
            }
            Event::End(_) => {
                depth = depth.checked_sub(1).ok_or(CODEC)?;
            }
            Event::DocType(_) | Event::PI(_) => return Err(INVALID),
            Event::Eof => break,
            _ => {}
        }
    }
    if !root || depth != 0 {
        return Err(CODEC);
    }
    let opts = resvg::usvg::Options {
        max_depth: MAX_SVG_DEPTH as u32,
        ..Default::default()
    };
    let resolvers = resvg::usvg::Resolvers {
        image_href: resvg::usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _, _| None),
            resolve_string: Box::new(|_, _, _| None),
        },
    };
    let tree = resvg::usvg::Tree::from_str(source, &opts, &resolvers).map_err(|_| CODEC)?;
    validate_svg_group(tree.root(), 0, true)?;
    if tree.clip_paths().len() > 32 {
        return Err(LIMIT);
    }
    for clip in tree.clip_paths() {
        if clip.clip_path().is_some() {
            return Err(INVALID);
        }
        validate_svg_group(clip.root(), 0, false)?;
    }
    Ok(tree)
}
fn validate_svg_group(
    group: &resvg::usvg::Group,
    isolated: usize,
    allow_clip: bool,
) -> Result<(), i64> {
    let depth = isolated + usize::from(group.should_isolate());
    if depth > MAX_SVG_ISOLATION {
        return Err(LIMIT);
    }
    if !group.filters().is_empty()
        || group.mask().is_some()
        || (!allow_clip && group.clip_path().is_some())
    {
        return Err(INVALID);
    }
    for node in group.children() {
        match node {
            resvg::usvg::Node::Group(child) => validate_svg_group(child, depth, allow_clip)?,
            resvg::usvg::Node::Path(_) => {}
            _ => return Err(INVALID),
        }
    }
    Ok(())
}
fn read_bounded(path: &Path, limit: usize) -> Result<Vec<u8>, i64> {
    checked_path(path)?;
    let file = File::open(path).map_err(|_| IO_ERROR)?;
    let meta = file.metadata().map_err(|_| IO_ERROR)?;
    if !meta.is_file() {
        return Err(INVALID);
    }
    if meta.len() > limit as u64 {
        return Err(LIMIT);
    }
    let mut bytes = Vec::new();
    file.take((limit + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| IO_ERROR)?;
    if bytes.len() > limit {
        return Err(LIMIT);
    }
    Ok(bytes)
}
fn format_id(f: ImageFormat) -> i64 {
    match f {
        ImageFormat::Png => 1,
        ImageFormat::Jpeg => 2,
        ImageFormat::WebP => 3,
        ImageFormat::Bmp => 4,
        ImageFormat::Gif => 5,
        ImageFormat::Tiff => 7,
        ImageFormat::Qoi => 8,
        _ => 0,
    }
}
#[derive(Clone, Copy, Debug)]
pub struct ImageInfo {
    pub code: i64,
    pub w: i64,
    pub h: i64,
    pub format: i64,
    pub alpha: i64,
    pub channels: i64,
    pub depth: i64,
    pub encoded: i64,
    pub icc: i64,
    pub exif: i64,
}
#[allow(non_snake_case)]
impl ImageInfo {
    fn failed(code: i64) -> Self {
        Self {
            code,
            w: 0,
            h: 0,
            format: 0,
            alpha: 0,
            channels: 0,
            depth: 0,
            encoded: 0,
            icc: 0,
            exif: 0,
        }
    }
    pub fn status(&self) -> i64 {
        self.code
    }
    pub fn ok(&self) -> bool {
        self.code == 0
    }
    pub fn width(&self) -> i64 {
        self.w
    }
    pub fn height(&self) -> i64 {
        self.h
    }
    pub fn format(&self) -> i64 {
        self.format
    }
    pub fn has_alpha(&self) -> bool {
        self.alpha != 0
    }
    pub fn channel_count(&self) -> i64 {
        self.channels
    }
    pub fn bits_per_pixel(&self) -> i64 {
        self.depth
    }
    pub fn encoded_bytes(&self) -> i64 {
        self.encoded
    }
    pub fn icc_bytes(&self) -> i64 {
        self.icc
    }
    pub fn exif_bytes(&self) -> i64 {
        self.exif
    }
    pub(crate) fn words(&self) -> [i64; 9] {
        [
            self.w,
            self.h,
            self.format,
            self.alpha,
            self.channels,
            self.depth,
            self.encoded,
            self.icc,
            self.exif,
        ]
    }
}
pub(crate) fn inspect_path(path: &Path) -> Result<ImageInfo, i64> {
    let bytes = read_bounded(path, MAX_INPUT)?;
    if let Ok(f) = format(&bytes) {
        let mut reader = ImageReader::with_format(Cursor::new(&bytes), f);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(MAX_DIM);
        limits.max_image_height = Some(MAX_DIM);
        limits.max_alloc = Some(MAX_BYTES as u64);
        reader.limits(limits);
        let mut decoder = reader.into_decoder().map_err(codec_error)?;
        let (w, h) = decoder.dimensions();
        dimensions(i64::from(w), i64::from(h))?;
        let c = decoder.color_type();
        let icc = decoder
            .icc_profile()
            .map_err(codec_error)?
            .map_or(0, |v| v.len() as i64);
        let exif = decoder
            .exif_metadata()
            .map_err(codec_error)?
            .map_or(0, |v| v.len() as i64);
        return Ok(ImageInfo {
            code: 0,
            w: i64::from(w),
            h: i64::from(h),
            format: format_id(f),
            alpha: i64::from(c.has_alpha()),
            channels: i64::from(c.channel_count()),
            depth: i64::from(c.bits_per_pixel()),
            encoded: bytes.len() as i64,
            icc,
            exif,
        });
    }
    let tree = svg_tree(std::str::from_utf8(&bytes).map_err(|_| CODEC)?)?;
    let size = tree.size().to_int_size();
    dimensions(i64::from(size.width()), i64::from(size.height()))?;
    Ok(ImageInfo {
        code: 0,
        w: i64::from(size.width()),
        h: i64::from(size.height()),
        format: 6,
        alpha: 1,
        channels: 4,
        depth: 32,
        encoded: bytes.len() as i64,
        icc: 0,
        exif: 0,
    })
}
fn filter_type(filter: i64) -> Result<FilterType, i64> {
    match filter {
        0 => Ok(FilterType::Nearest),
        1 => Ok(FilterType::Triangle),
        2 => Ok(FilterType::CatmullRom),
        3 => Ok(FilterType::Gaussian),
        4 => Ok(FilterType::Lanczos3),
        _ => Err(INVALID),
    }
}
fn byte(v: f64) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}
fn luma(p: [u8; 4]) -> u8 {
    ((77 * u32::from(p[0]) + 150 * u32::from(p[1]) + 29 * u32::from(p[2]) + 128) >> 8) as u8
}
fn premultiply(img: &RgbaImage) -> RgbaImage {
    let mut out = img.clone();
    for p in out.pixels_mut() {
        let a = u32::from(p[3]);
        for c in &mut p.0[..3] {
            *c = ((u32::from(*c) * a + 127) / 255) as u8;
        }
    }
    out
}
fn unpremultiply(img: &mut RgbaImage) {
    for p in img.pixels_mut() {
        let a = u32::from(p[3]);
        if a == 0 {
            p.0 = [0; 4];
        } else if a != 255 {
            for c in &mut p.0[..3] {
                *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}
fn opaque(img: &RgbaImage) -> bool {
    img.pixels().all(|p| p[3] == 255)
}
// Filter alpha and premultiplied RGB together so transparent pixels cannot
// tint visible edges. Keep nearest-neighbor exact, including hidden RGB.
fn resize_alpha(img: &RgbaImage, w: u32, h: u32, filter: FilterType) -> RgbaImage {
    if filter == FilterType::Nearest || opaque(img) {
        return imageops::resize(img, w, h, filter);
    }
    let premult = premultiply(img);
    let mut out = imageops::resize(&premult, w, h, filter);
    unpremultiply(&mut out);
    out
}
// Separable, edge-clamped sliding sum: O(pixels), independent of blur radius.
// Each pass rounds to the nearest u8. Input/output are premultiplied when
// alpha is present; the caller unpremultiplies once after the final pass.
fn box_pass(img: &RgbaImage, radius: usize, horizontal: bool) -> RgbaImage {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let (lines, length) = if horizontal { (h, w) } else { (w, h) };
    let mut out = RgbaImage::new(img.width(), img.height());
    let src = img.as_raw();
    let dst: &mut [u8] = out.as_mut();
    let count = (radius * 2 + 1) as u32;
    for line in 0..lines {
        let offset = |p: usize| -> usize {
            if horizontal {
                (line * w + p) * 4
            } else {
                (p * w + line) * 4
            }
        };
        let mut sums = [0u32; 4];
        for k in 0..=radius * 2 {
            let i = offset(k.saturating_sub(radius).min(length - 1));
            for c in 0..4 {
                sums[c] += u32::from(src[i + c]);
            }
        }
        for p in 0..length {
            let i = offset(p);
            for c in 0..4 {
                dst[i + c] = ((sums[c] + count / 2) / count) as u8;
            }
            if p + 1 < length {
                let old = offset(p.saturating_sub(radius));
                let new = offset((p + radius + 1).min(length - 1));
                for c in 0..4 {
                    sums[c] = sums[c] - u32::from(src[old + c]) + u32::from(src[new + c]);
                }
            }
        }
    }
    out
}
fn sample(img: &RgbaImage, x: i64, y: i64, fill: Rgba<u8>) -> Rgba<u8> {
    if x < 0 || y < 0 || x >= i64::from(img.width()) || y >= i64::from(img.height()) {
        fill
    } else {
        *img.get_pixel(x as u32, y as u32)
    }
}
fn bilinear(img: &RgbaImage, x: f64, y: f64, fill: Rgba<u8>) -> Rgba<u8> {
    let (left, top) = (x.floor() as i64, y.floor() as i64);
    let (fx, fy) = (x - left as f64, y - top as f64);
    let taps = [
        (sample(img, left, top, fill), (1.0 - fx) * (1.0 - fy)),
        (sample(img, left + 1, top, fill), fx * (1.0 - fy)),
        (sample(img, left, top + 1, fill), (1.0 - fx) * fy),
        (sample(img, left + 1, top + 1, fill), fx * fy),
    ];
    let mut sums = [0.0; 3];
    let mut alpha = 0.0;
    for (p, weight) in taps {
        let a = f64::from(p[3]) * weight;
        alpha += a;
        for c in 0..3 {
            sums[c] += f64::from(p[c]) * a;
        }
    }
    let a = byte(alpha);
    if a == 0 || alpha <= 0.0 {
        Rgba([0; 4])
    } else {
        Rgba([
            byte(sums[0] / alpha),
            byte(sums[1] / alpha),
            byte(sums[2] / alpha),
            a,
        ])
    }
}
// Return the visible intersection in destination coordinates. Saturating
// endpoint arithmetic avoids overflow even for i64::MIN/MAX positions.
fn overlap(
    base: &RgbaImage,
    layer: &RgbaImage,
    x: i64,
    y: i64,
) -> Option<(u32, u32, u32, u32, u32, u32)> {
    let (w, h) = (i64::from(base.width()), i64::from(base.height()));
    let (left, top) = (x.max(0), y.max(0));
    let right = x.saturating_add(i64::from(layer.width())).min(w);
    let bottom = y.saturating_add(i64::from(layer.height())).min(h);
    if left >= right || top >= bottom {
        return None;
    }
    Some((
        left as u32,
        top as u32,
        (left - x) as u32,
        (top - y) as u32,
        (right - left) as u32,
        (bottom - top) as u32,
    ))
}
fn source_over(dst: Rgba<u8>, src: Rgba<u8>, opacity: f64) -> Rgba<u8> {
    if src[3] == 0 || opacity == 0.0 {
        return dst;
    }
    if src[3] == 255 && opacity == 1.0 {
        return src;
    }
    let sa = f64::from(src[3]) / 255.0 * opacity;
    let da = f64::from(dst[3]) / 255.0;
    let dw = da * (1.0 - sa);
    let out_a = sa + dw;
    let alpha = byte(out_a * 255.0);
    if alpha == 0 {
        return Rgba([0; 4]);
    }
    let rgb = |i| byte((f64::from(src[i]) * sa + f64::from(dst[i]) * dw) / out_a);
    Rgba([rgb(0), rgb(1), rgb(2), alpha])
}
fn composite_into(base: &mut RgbaImage, layer: &RgbaImage, x: i64, y: i64, opacity: f64) {
    if opacity == 0.0 {
        return;
    }
    if let Some((dx, dy, sx, sy, w, h)) = overlap(base, layer, x, y) {
        for row in 0..h {
            for col in 0..w {
                let src = *layer.get_pixel(sx + col, sy + row);
                let p = base.get_pixel_mut(dx + col, dy + row);
                *p = source_over(*p, src, opacity);
            }
        }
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

    pub(crate) fn bitmap_fill_rect(
        &mut self,
        id: i64,
        x: i64,
        y: i64,
        w: i64,
        h: i64,
        rgba: i64,
    ) -> Result<i64, i64> {
        let pixel = color(rgba)?.0;
        let image = self.get_mut(id)?;
        let (x, y, w, h) = bitmap_rect(image, x, y, w, h)?;
        let stride = image.width() as usize * 4;
        let raw: &mut [u8] = image.as_mut();
        for row in y..y + h {
            let start = row * stride + x * 4;
            for p in raw[start..start + w * 4].as_chunks_mut::<4>().0 {
                p.copy_from_slice(&pixel)
            }
        }
        Ok(0)
    }
    pub(crate) fn bitmap_blit_rect(
        &mut self,
        dest: i64,
        source: i64,
        rect: [i64; 6],
    ) -> Result<i64, i64> {
        let [sx, sy, w, h, dx, dy] = rect;
        // Both rectangles are validated before any mutation.
        let (sx, sy, w, h) = bitmap_rect(self.get(source)?, sx, sy, w, h)?;
        let (dx, dy, _, _) = bitmap_rect(self.get(dest)?, dx, dy, w as i64, h as i64)?;
        let src_stride = self.get(source)?.width() as usize * 4;
        let dst_stride = self.get(dest)?.width() as usize * 4;
        let width = w * 4;
        if dest == source {
            // Same resource token may alias: copy rows in overlap-safe order,
            // and copy_within handles horizontal overlap (memmove semantics).
            let raw: &mut [u8] = self.get_mut(dest)?.as_mut();
            for i in 0..h {
                let row = if dy > sy { h - 1 - i } else { i };
                let src = (sy + row) * src_stride + sx * 4;
                let dst = (dy + row) * dst_stride + dx * 4;
                raw.copy_within(src..src + width, dst);
            }
        } else {
            // At most one checked RGBA row (16 KiB) of scratch, not a second bitmap.
            let mut row = vec![0; width];
            for i in 0..h {
                let src = (sy + i) * src_stride + sx * 4;
                let dst = (dy + i) * dst_stride + dx * 4;
                row.copy_from_slice(&self.get(source)?.as_raw()[src..src + width]);
                let raw: &mut [u8] = self.get_mut(dest)?.as_mut();
                raw[dst..dst + width].copy_from_slice(&row);
            }
        }
        Ok(0)
    }
    pub(crate) fn bitmap_import(
        &mut self,
        width: i64,
        height: i64,
        stride: i64,
        format: i64,
        bytes: &[u8],
    ) -> Result<i64, i64> {
        let (w, h, rgba_bytes) = dimensions(width, height)?;
        let (stride, bpp, needed) = bitmap_layout(w, h, stride, format)?;
        if bytes.len() != needed {
            return Err(INVALID);
        }
        self.reserve(rgba_bytes)?;
        let mut image = RgbaImage::new(w, h);
        bitmap_write_rows(&mut image, bytes, stride, bpp, format);
        self.insert(image)
    }
    pub(crate) fn bitmap_read(
        &self,
        id: i64,
        stride: i64,
        format: i64,
        out: &mut [u8],
    ) -> Result<i64, i64> {
        let image = self.get(id)?;
        let (stride, bpp, needed) = bitmap_layout(image.width(), image.height(), stride, format)?;
        if out.len() < needed {
            return Err(CAPACITY);
        }
        bitmap_read_rows(image, &mut out[..needed], stride, bpp, format);
        Ok(needed as i64)
    }
    pub(crate) fn bitmap_write(
        &mut self,
        id: i64,
        stride: i64,
        format: i64,
        input: &[u8],
    ) -> Result<i64, i64> {
        let image = self.get_mut(id)?;
        let (stride, bpp, needed) = bitmap_layout(image.width(), image.height(), stride, format)?;
        if input.len() != needed {
            return Err(INVALID);
        }
        bitmap_write_rows(image, input, stride, bpp, format);
        Ok(needed as i64)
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
    /// Opens a picture of any usual camera size turned the way it was taken and no
    /// larger than `side` on either side. The full picture never becomes a handle.
    pub(crate) fn open_fit(&mut self, path: &Path, side: i64) -> Result<i64, i64> {
        use image::ImageDecoder;
        checked_path(path)?;
        let (side, _, _) = dimensions(side, side)?;
        let meta = std::fs::metadata(path).map_err(|_| IO_ERROR)?;
        if !meta.is_file() {
            return Err(INVALID);
        }
        if meta.len() > MAX_INPUT as u64 {
            return Err(LIMIT);
        }
        let data = std::fs::read(path).map_err(|_| IO_ERROR)?;
        let mut reader = ImageReader::with_format(Cursor::new(&data[..]), format(&data)?);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(MAX_SOURCE_DIM);
        limits.max_image_height = Some(MAX_SOURCE_DIM);
        limits.max_alloc = Some(MAX_SOURCE_BYTES);
        reader.limits(limits);
        let mut decoder = reader.into_decoder().map_err(codec_error)?;
        let turned = decoder
            .orientation()
            .unwrap_or(image::metadata::Orientation::NoTransforms);
        let mut img = image::DynamicImage::from_decoder(decoder).map_err(codec_error)?;
        if img.width() > side || img.height() > side {
            img = img.resize(side, side, FilterType::Triangle);
        }
        img.apply_orientation(turned);
        self.insert(img.into_rgba8())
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
        let filter = filter_type(filter)?;
        let img = self.get(id)?;
        self.reserve(len)?;
        self.insert(resize_alpha(img, w, h, filter))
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
    pub(crate) fn blur(&mut self, id: i64, radius: i64) -> Result<i64, i64> {
        if !(0..=64).contains(&radius) {
            return Err(INVALID);
        }
        if radius == 0 {
            return self.copy(id);
        }
        let img = self.get(id)?;
        self.reserve(img.as_raw().len())?;
        let radius = radius as usize;
        if opaque(img) {
            let horizontal = box_pass(img, radius, true);
            return self.insert(box_pass(&horizontal, radius, false));
        }
        let premult = premultiply(img);
        let horizontal = box_pass(&premult, radius, true);
        drop(premult);
        let mut out = box_pass(&horizontal, radius, false);
        unpremultiply(&mut out);
        self.insert(out)
    }
    pub(crate) fn gaussian(&mut self, id: i64, sigma: f64) -> Result<i64, i64> {
        if !(0.0..=32.0).contains(&sigma) {
            return Err(INVALID);
        }
        if sigma as f32 == 0.0 {
            return self.copy(id);
        }
        let img = self.get(id)?;
        self.reserve(img.as_raw().len())?;
        if opaque(img) {
            return self.insert(imageops::blur(img, sigma as f32));
        }
        let premult = premultiply(img);
        let mut out = imageops::blur(&premult, sigma as f32);
        unpremultiply(&mut out);
        self.insert(out)
    }
    pub(crate) fn rotate(
        &mut self,
        id: i64,
        degrees: f64,
        filter: i64,
        fill: i64,
    ) -> Result<i64, i64> {
        if !degrees.is_finite() || !(0..=1).contains(&filter) {
            return Err(INVALID);
        }
        let fill = color(fill)?;
        let degrees = degrees.rem_euclid(360.0);
        // Exact quadrants preserve every byte and never add a spurious row
        // from rounding trigonometric values near zero.
        match degrees {
            0.0 | 360.0 => return self.copy(id),
            90.0 => return self.transform(id, 2),
            180.0 => return self.transform(id, 3),
            270.0 => return self.transform(id, 4),
            _ => (),
        }
        let img = self.get(id)?;
        let (sin, cos) = degrees.to_radians().sin_cos();
        let (src_w, src_h) = (f64::from(img.width()), f64::from(img.height()));
        let w = (src_w * cos.abs() + src_h * sin.abs()).ceil() as i64;
        let h = (src_w * sin.abs() + src_h * cos.abs()).ceil() as i64;
        let (w, h, len) = dimensions(w, h)?;
        self.reserve(len)?;
        let (sx, sy) = ((src_w - 1.0) * 0.5, (src_h - 1.0) * 0.5);
        let (dx, dy) = ((f64::from(w) - 1.0) * 0.5, (f64::from(h) - 1.0) * 0.5);
        let mut out = RgbaImage::new(w, h);
        for (x, y, p) in out.enumerate_pixels_mut() {
            let (x, y) = (f64::from(x) - dx, f64::from(y) - dy);
            let px = cos * x + sin * y + sx;
            let py = -sin * x + cos * y + sy;
            *p = if filter == 0 {
                sample(img, px.round() as i64, py.round() as i64, fill)
            } else {
                bilinear(img, px, py, fill)
            };
        }
        self.insert(out)
    }
    pub(crate) fn composite(
        &mut self,
        id: i64,
        other: i64,
        x: i64,
        y: i64,
        opacity: f64,
    ) -> Result<i64, i64> {
        if !(0.0..=1.0).contains(&opacity) {
            return Err(INVALID);
        }
        let base = self.get(id)?;
        let layer = self.get(other)?;
        self.reserve(base.as_raw().len())?;
        let mut out = base.clone();
        composite_into(&mut out, layer, x, y, opacity);
        self.insert(out)
    }
    pub(crate) fn mask(
        &mut self,
        id: i64,
        other: i64,
        x: i64,
        y: i64,
        alpha_only: bool,
    ) -> Result<i64, i64> {
        let base = self.get(id)?;
        let mask = self.get(other)?;
        self.reserve(base.as_raw().len())?;
        let mut out = base.clone();
        if let Some((dx, dy, sx, sy, w, h)) = overlap(base, mask, x, y) {
            for row in 0..h {
                for col in 0..w {
                    let m = *mask.get_pixel(sx + col, sy + row);
                    let p = out.get_pixel_mut(dx + col, dy + row);
                    let old = u32::from(p[3]);
                    let alpha = u32::from(m[3]);
                    p[3] = if alpha_only {
                        ((old * alpha + 127) / 255) as u8
                    } else {
                        ((old * alpha * u32::from(luma(m.0)) + 32512) / 65025) as u8
                    };
                }
            }
        }
        self.insert(out)
    }
    pub(crate) fn adjust(&mut self, id: i64, op: i64, amount: f64) -> Result<i64, i64> {
        if match op {
            0 | 1 => !(-1.0..=1.0).contains(&amount),
            2 => !(0.0..=1.0).contains(&amount),
            _ => true,
        } {
            return Err(INVALID);
        }
        let img = self.get(id)?;
        self.reserve(img.as_raw().len())?;
        let mut out = img.clone();
        let factor = if op == 1 && amount != 1.0 {
            (1.0 + amount) / (1.0 - amount)
        } else {
            0.0
        };
        for p in out.pixels_mut() {
            if op == 2 {
                p[3] = byte(f64::from(p[3]) * amount);
            } else {
                for c in &mut p.0[..3] {
                    let v = f64::from(*c);
                    *c = if op == 0 {
                        byte(if amount >= 0.0 {
                            v + (255.0 - v) * amount
                        } else {
                            v * (1.0 + amount)
                        })
                    } else if amount == 1.0 {
                        if *c >= 128 {
                            255
                        } else {
                            0
                        }
                    } else {
                        byte((v - 128.0) * factor + 128.0)
                    };
                }
            }
        }
        self.insert(out)
    }
    // One LUT setup and a single linear scan; alpha is unchanged.
    fn rgb_lut(&mut self, id: i64, tables: &[[u8; 256]; 3]) -> Result<i64, i64> {
        let img = self.get(id)?;
        self.reserve(img.as_raw().len())?;
        let mut out = img.clone();
        for p in out.pixels_mut() {
            for (c, table) in p.0[..3].iter_mut().zip(tables) {
                *c = table[usize::from(*c)];
            }
        }
        self.insert(out)
    }
    pub(crate) fn gamma(&mut self, id: i64, gamma: f64) -> Result<i64, i64> {
        if !(0.1..=10.0).contains(&gamma) {
            return Err(INVALID);
        }
        let mut table = [0; 256];
        let reciprocal = gamma.recip();
        for (i, value) in table.iter_mut().enumerate() {
            *value = byte(255.0 * (i as f64 / 255.0).powf(reciprocal));
        }
        self.rgb_lut(id, &[table; 3])
    }
    pub(crate) fn levels(&mut self, id: i64, low: i64, high: i64) -> Result<i64, i64> {
        if !(0..=255).contains(&low) || !(0..=255).contains(&high) || high <= low {
            return Err(INVALID);
        }
        let span = high - low;
        let mut table = [0; 256];
        for (i, value) in table.iter_mut().enumerate() {
            *value = (((i as i64 - low).clamp(0, span) * 255 + span / 2) / span) as u8;
        }
        self.rgb_lut(id, &[table; 3])
    }
    pub(crate) fn channel(&mut self, id: i64, channel: i64) -> Result<i64, i64> {
        if !(0..=4).contains(&channel) {
            return Err(INVALID);
        }
        let img = self.get(id)?;
        self.reserve(img.as_raw().len())?;
        let mut out = img.clone();
        for p in out.pixels_mut() {
            let v = if channel == 4 {
                luma(p.0)
            } else {
                p[channel as usize]
            };
            p.0 = [v, v, v, 255];
        }
        self.insert(out)
    }
    pub(crate) fn equalize_rgb(&mut self, id: i64) -> Result<i64, i64> {
        let img = self.get(id)?;
        // u64 is sufficient even at the maximum allowed image dimensions.
        let mut bins = [[0u64; 256]; 3];
        for p in img.pixels() {
            for c in 0..3 {
                bins[c][usize::from(p[c])] += 1;
            }
        }
        let total = u64::from(img.width()) * u64::from(img.height());
        let mut tables = [[0u8; 256]; 3];
        for (histogram, table) in bins.iter().zip(&mut tables) {
            let first = histogram.iter().copied().find(|v| *v != 0).unwrap_or(0);
            let span = total - first;
            let mut accum = 0u64;
            for (i, (count, value)) in histogram.iter().zip(table).enumerate() {
                accum += count;
                // Constant channels retain their original value.
                *value = (accum.saturating_sub(first) * 255 + span / 2)
                    .checked_div(span)
                    .map_or(i as u8, |v| v as u8);
            }
        }
        self.rgb_lut(id, &tables)
    }
    pub(crate) fn sepia(&mut self, id: i64) -> Result<i64, i64> {
        let img = self.get(id)?;
        self.reserve(img.as_raw().len())?;
        let mut out = img.clone();
        for p in out.pixels_mut() {
            let (r, g, b) = (f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
            p[0] = byte(0.393 * r + 0.769 * g + 0.189 * b);
            p[1] = byte(0.349 * r + 0.686 * g + 0.168 * b);
            p[2] = byte(0.272 * r + 0.534 * g + 0.131 * b);
        }
        self.insert(out)
    }
    pub(crate) fn threshold(&mut self, id: i64, level: i64) -> Result<i64, i64> {
        let level = u8::try_from(level).map_err(|_| INVALID)?;
        let img = self.get(id)?;
        self.reserve(img.as_raw().len())?;
        let mut out = img.clone();
        for p in out.pixels_mut() {
            let v = if luma(p.0) >= level { 255 } else { 0 };
            p.0[..3].fill(v);
        }
        self.insert(out)
    }
    pub(crate) fn pixelate(&mut self, id: i64, block: i64) -> Result<i64, i64> {
        if !(1..=256).contains(&block) {
            return Err(INVALID);
        }
        if block == 1 {
            return self.copy(id);
        }
        let img = self.get(id)?;
        self.reserve(img.as_raw().len())?;
        let mut out = RgbaImage::new(img.width(), img.height());
        let block = block as u32;
        for top in (0..img.height()).step_by(block as usize) {
            for left in (0..img.width()).step_by(block as usize) {
                let right = (left + block).min(img.width());
                let bottom = (top + block).min(img.height());
                let count = u64::from((right - left) * (bottom - top));
                let mut color = [0u64; 3];
                let mut alpha = 0u64;
                for y in top..bottom {
                    for x in left..right {
                        let p = img.get_pixel(x, y);
                        let a = u64::from(p[3]);
                        alpha += a;
                        for c in 0..3 {
                            color[c] += u64::from(p[c]) * a;
                        }
                    }
                }
                let a = ((alpha + count / 2) / count) as u8;
                let mut p = Rgba([0, 0, 0, a]);
                if a > 0 && alpha > 0 {
                    for c in 0..3 {
                        p[c] = ((color[c] + alpha / 2) / alpha) as u8;
                    }
                }
                for y in top..bottom {
                    for x in left..right {
                        out.put_pixel(x, y, p);
                    }
                }
            }
        }
        self.insert(out)
    }
    pub(crate) fn sharpen(&mut self, id: i64, amount: f64) -> Result<i64, i64> {
        if !(0.0..=4.0).contains(&amount) {
            return Err(INVALID);
        }
        if amount == 0.0 {
            return self.copy(id);
        }
        let img = self.get(id)?;
        self.reserve(img.as_raw().len())?;
        let mut out = img.clone();
        for (x, y, p) in out.enumerate_pixels_mut() {
            let center = *img.get_pixel(x, y);
            if center[3] == 0 {
                continue;
            }
            let neighbors = [
                img.get_pixel(x.saturating_sub(1), y),
                img.get_pixel((x + 1).min(img.width() - 1), y),
                img.get_pixel(x, y.saturating_sub(1)),
                img.get_pixel(x, (y + 1).min(img.height() - 1)),
            ];
            for c in 0..3 {
                let v = f64::from(center[c]);
                // Transparent neighbors contribute no hidden color; partially
                // transparent ones contribute in proportion to their alpha.
                let delta = neighbors
                    .iter()
                    .map(|n| (v - f64::from(n[c])) * f64::from(n[3]) / 255.0)
                    .sum::<f64>();
                p[c] = byte(v + amount * delta);
            }
        }
        self.insert(out)
    }
    pub(crate) fn tint(&mut self, id: i64, rgba: i64, amount: f64) -> Result<i64, i64> {
        if !(0.0..=1.0).contains(&amount) {
            return Err(INVALID);
        }
        let tint = color(rgba)?;
        let img = self.get(id)?;
        self.reserve(img.as_raw().len())?;
        let mut out = img.clone();
        for p in out.pixels_mut() {
            for c in 0..3 {
                let v = f64::from(p[c]);
                p[c] = byte(v + (f64::from(tint[c]) - v) * amount);
            }
        }
        self.insert(out)
    }
    pub(crate) fn contain(
        &mut self,
        id: i64,
        w: i64,
        h: i64,
        filter: i64,
        fill: i64,
    ) -> Result<i64, i64> {
        let (w, h, len) = dimensions(w, h)?;
        let filter = filter_type(filter)?;
        let fill = color(fill)?;
        let img = self.get(id)?;
        self.reserve(len)?;
        let (ow, oh) = (u64::from(img.width()), u64::from(img.height()));
        let (tw, th) = (u64::from(w), u64::from(h));
        let (rw, rh) = if tw * oh <= th * ow {
            (tw, ((oh * tw + ow / 2) / ow).clamp(1, th))
        } else {
            (((ow * th + oh / 2) / oh).clamp(1, tw), th)
        };
        let resized = resize_alpha(img, rw as u32, rh as u32, filter);
        let mut out = RgbaImage::from_pixel(w, h, fill);
        composite_into(
            &mut out,
            &resized,
            i64::from((w - rw as u32) / 2),
            i64::from((h - rh as u32) / 2),
            1.0,
        );
        self.insert(out)
    }
    pub(crate) fn cover(&mut self, id: i64, w: i64, h: i64, filter: i64) -> Result<i64, i64> {
        let (w, h, len) = dimensions(w, h)?;
        let filter = filter_type(filter)?;
        let img = self.get(id)?;
        self.reserve(len)?;
        let (ow, oh) = (u64::from(img.width()), u64::from(img.height()));
        let (tw, th) = (u64::from(w), u64::from(h));
        // Center-crop before scaling, avoiding arbitrarily large intermediate
        // images for very different input and output aspect ratios.
        let (cw, ch) = if ow * th > oh * tw {
            (((oh * tw + th / 2) / th).clamp(1, ow), oh)
        } else {
            (ow, ((ow * th + tw / 2) / tw).clamp(1, oh))
        };
        if cw == ow && ch == oh {
            return self.insert(resize_alpha(img, w, h, filter));
        }
        let cropped = imageops::crop_imm(
            img,
            ((ow - cw) / 2) as u32,
            ((oh - ch) / 2) as u32,
            cw as u32,
            ch as u32,
        )
        .to_image();
        self.insert(resize_alpha(&cropped, w, h, filter))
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

    pub(crate) fn render_svg(&mut self, source: &str, width: i64, height: i64) -> Result<i64, i64> {
        let (w, h, bytes) = dimensions(width, height)?;
        if bytes / 4 > MAX_SVG_PIXELS {
            return Err(LIMIT);
        }
        self.reserve(bytes)?;
        let tree = svg_tree(source)?;
        let size = tree.size();
        let sx = w as f32 / size.width();
        let sy = h as f32 / size.height();
        let scale = sx.min(sy);
        if !scale.is_finite() || scale <= 0.0 {
            return Err(INVALID);
        }
        let dx = (w as f32 - size.width() * scale) * 0.5;
        let dy = (h as f32 - size.height() * scale) * 0.5;
        let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h).ok_or(LIMIT)?;
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, dx, dy),
            &mut pixmap.as_mut(),
        );
        let mut rgba = pixmap.take();
        for p in rgba.as_chunks_mut::<4>().0 {
            let alpha = u32::from(p[3]);
            for c in &mut p[..3] {
                *c = (u32::from(*c) * 255 + alpha / 2)
                    .checked_div(alpha)
                    .unwrap_or(0)
                    .min(255) as u8;
            }
        }
        self.insert(RgbaImage::from_raw(w, h, rgba).ok_or(CODEC)?)
    }
    pub(crate) fn open_svg(&mut self, path: &Path, width: i64, height: i64) -> Result<i64, i64> {
        let bytes = read_bounded(path, MAX_SVG_BYTES)?;
        self.render_svg(
            std::str::from_utf8(&bytes).map_err(|_| CODEC)?,
            width,
            height,
        )
    }
    pub(crate) fn encode_with(&self, id: i64, options: ImageOptions) -> Result<Vec<u8>, i64> {
        let img = self.get(id)?;
        let mut out = CappedOutput::new(MAX_INPUT);
        let ImageOptions { format, a, b, c } = options;
        if matches!(format, 3..=5) && [a, b, c] == [0, 0, 0] {
            return self.encode(
                id,
                match format {
                    3 => 102,
                    4 => 101,
                    _ => 103,
                },
            );
        }
        let result = (|| -> Result<(), i64> {
            match format {
                1 => {
                    let level = match a {
                        0 => PngCompression::Uncompressed,
                        1..=9 => PngCompression::Level(a as u8),
                        _ => return Err(INVALID),
                    };
                    let filter = match b {
                        0 => PngFilterType::Adaptive,
                        1 => PngFilterType::NoFilter,
                        2 => PngFilterType::Sub,
                        3 => PngFilterType::Up,
                        4 => PngFilterType::Avg,
                        5 => PngFilterType::Paeth,
                        _ => return Err(INVALID),
                    };
                    if !(0..=1).contains(&c) {
                        return Err(INVALID);
                    }
                    let enc = PngEncoder::new_with_quality(&mut out, level, filter);
                    if c == 1 {
                        enc.write_image(
                            img.as_raw(),
                            img.width(),
                            img.height(),
                            ExtendedColorType::Rgba8,
                        )
                        .map_err(codec_error)?
                    } else {
                        let rgb: Vec<u8> = img
                            .pixels()
                            .flat_map(|p| p.0[..3].iter().copied())
                            .collect();
                        enc.write_image(&rgb, img.width(), img.height(), ExtendedColorType::Rgb8)
                            .map_err(codec_error)?;
                    }
                }
                2 => {
                    if !(1..=100).contains(&a) || !(0..=1).contains(&b) {
                        return Err(INVALID);
                    }
                    let sample = match c {
                        0 => jpeg_encoder::SamplingFactor::F_1_1,
                        1 => jpeg_encoder::SamplingFactor::F_2_1,
                        2 => jpeg_encoder::SamplingFactor::F_2_2,
                        _ => return Err(INVALID),
                    };
                    let mut enc = jpeg_encoder::Encoder::new(&mut out, a as u8);
                    enc.set_sampling_factor(sample);
                    enc.set_progressive(b == 1);
                    let rgb: Vec<u8> = img
                        .pixels()
                        .flat_map(|p| p.0[..3].iter().copied())
                        .collect();
                    enc.encode(
                        &rgb,
                        img.width() as u16,
                        img.height() as u16,
                        jpeg_encoder::ColorType::Rgb,
                    )
                    .map_err(|_| CODEC)?;
                }
                7 if [a, b, c] == [0, 0, 0] => TiffEncoder::new(&mut out)
                    .write_image(
                        img.as_raw(),
                        img.width(),
                        img.height(),
                        ExtendedColorType::Rgba8,
                    )
                    .map_err(codec_error)?,
                8 if [a, b, c] == [0, 0, 0] => QoiEncoder::new(&mut out)
                    .write_image(
                        img.as_raw(),
                        img.width(),
                        img.height(),
                        ExtendedColorType::Rgba8,
                    )
                    .map_err(codec_error)?,
                _ => return Err(INVALID),
            }
            Ok(())
        })();
        out.finish(result)
    }
    pub(crate) fn save_with(
        &self,
        id: i64,
        path: &Path,
        options: ImageOptions,
    ) -> Result<i64, i64> {
        checked_path(path)?;
        match std::fs::metadata(path) {
            Ok(m) if !m.is_file() => return Err(INVALID),
            Ok(_) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(_) => return Err(IO_ERROR),
        }
        let bytes = self.encode_with(id, options)?;
        let mut file = File::create(path).map_err(|_| IO_ERROR)?;
        file.write_all(&bytes).map_err(|_| IO_ERROR)?;
        file.flush().map_err(|_| IO_ERROR)?;
        Ok(0)
    }
    pub(crate) fn encode(&self, id: i64, format: i64) -> Result<Vec<u8>, i64> {
        let img = self.get(id)?;
        let mut out = CappedOutput::new(MAX_INPUT);
        let result = (|| -> Result<(), i64> {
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
            } else if format == 101 {
                BmpEncoder::new(&mut out)
                    .encode(
                        img.as_raw(),
                        img.width(),
                        img.height(),
                        ExtendedColorType::Rgba8,
                    )
                    .map_err(codec_error)?;
            } else if format == 102 {
                WebPEncoder::new_lossless(&mut out)
                    .encode(
                        img.as_raw(),
                        img.width(),
                        img.height(),
                        ExtendedColorType::Rgba8,
                    )
                    .map_err(codec_error)?;
            } else if format == 103 {
                GifEncoder::new_with_speed(&mut out, 10)
                    .encode(
                        img.as_raw(),
                        img.width(),
                        img.height(),
                        ExtendedColorType::Rgba8,
                    )
                    .map_err(codec_error)?;
            } else {
                return Err(INVALID);
            }
            Ok(())
        })();
        out.finish(result)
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
    pub fn open_fit(path: impl AsRef<Path>, side: i64) -> Self {
        Self::from_handle(access(|s| s.open_fit(path.as_ref(), side)))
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
    pub fn byte_length(&self) -> i64 {
        access(|s| s.length(self.handle))
    }
    pub fn get_pixel(&self, x: i64, y: i64) -> i64 {
        access(|s| s.pixel(self.handle, x, y))
    }
    pub fn set_pixel(&self, x: i64, y: i64, rgba: i64) -> i64 {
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
    pub fn flip_horizontal(&self) -> Self {
        self.transform(0)
    }
    pub fn flip_vertical(&self) -> Self {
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
    pub fn blur(&self, radius: i64) -> Self {
        Self::from_handle(access(|s| s.blur(self.handle, radius)))
    }
    pub fn gaussian(&self, sigma: f64) -> Self {
        Self::from_handle(access(|s| s.gaussian(self.handle, sigma)))
    }
    pub fn rotate(&self, degrees: f64) -> Self {
        self.rotate_with(degrees, 1, 0)
    }
    pub fn rotate_with(&self, degrees: f64, filter: i64, fill: i64) -> Self {
        Self::from_handle(access(|s| s.rotate(self.handle, degrees, filter, fill)))
    }
    pub fn composite(&self, other: Self, x: i64, y: i64) -> Self {
        self.composite_with(other, x, y, 1.0)
    }
    pub fn composite_with(&self, other: Self, x: i64, y: i64, opacity: f64) -> Self {
        Self::from_handle(access(|s| {
            s.composite(self.handle, other.handle, x, y, opacity)
        }))
    }
    pub fn mask(&self, other: Self) -> Self {
        self.mask_at(other, 0, 0)
    }
    pub fn mask_at(&self, other: Self, x: i64, y: i64) -> Self {
        Self::from_handle(access(|s| s.mask(self.handle, other.handle, x, y, false)))
    }
    pub fn mask_alpha(&self, other: Self) -> Self {
        self.mask_alpha_at(other, 0, 0)
    }
    pub fn mask_alpha_at(&self, other: Self, x: i64, y: i64) -> Self {
        Self::from_handle(access(|s| s.mask(self.handle, other.handle, x, y, true)))
    }
    pub fn brightness(&self, amount: f64) -> Self {
        Self::from_handle(access(|s| s.adjust(self.handle, 0, amount)))
    }
    pub fn contrast(&self, amount: f64) -> Self {
        Self::from_handle(access(|s| s.adjust(self.handle, 1, amount)))
    }
    pub fn opacity(&self, amount: f64) -> Self {
        Self::from_handle(access(|s| s.adjust(self.handle, 2, amount)))
    }
    pub fn gamma(&self, gamma: f64) -> Self {
        Self::from_handle(access(|s| s.gamma(self.handle, gamma)))
    }
    pub fn levels(&self, low: i64, high: i64) -> Self {
        Self::from_handle(access(|s| s.levels(self.handle, low, high)))
    }
    pub fn channel(&self, channel: i64) -> Self {
        Self::from_handle(access(|s| s.channel(self.handle, channel)))
    }
    pub fn equalize_rgb(&self) -> Self {
        Self::from_handle(access(|s| s.equalize_rgb(self.handle)))
    }
    pub fn sepia(&self) -> Self {
        Self::from_handle(access(|s| s.sepia(self.handle)))
    }
    pub fn threshold(&self, level: i64) -> Self {
        Self::from_handle(access(|s| s.threshold(self.handle, level)))
    }
    pub fn pixelate(&self, block: i64) -> Self {
        Self::from_handle(access(|s| s.pixelate(self.handle, block)))
    }
    pub fn sharpen(&self, amount: f64) -> Self {
        Self::from_handle(access(|s| s.sharpen(self.handle, amount)))
    }
    pub fn tint(&self, rgba: i64, amount: f64) -> Self {
        Self::from_handle(access(|s| s.tint(self.handle, rgba, amount)))
    }
    pub fn contain(&self, width: i64, height: i64) -> Self {
        self.contain_with(width, height, 4, 0)
    }
    pub fn contain_with(&self, width: i64, height: i64, filter: i64, fill: i64) -> Self {
        Self::from_handle(access(|s| {
            s.contain(self.handle, width, height, filter, fill)
        }))
    }
    pub fn cover(&self, width: i64, height: i64) -> Self {
        self.cover_with(width, height, 4)
    }
    pub fn cover_with(&self, width: i64, height: i64, filter: i64) -> Self {
        Self::from_handle(access(|s| s.cover(self.handle, width, height, filter)))
    }
    pub fn save_bmp(&self, path: impl AsRef<Path>) -> i64 {
        access(|s| s.save(self.handle, path.as_ref(), 101))
    }
    pub fn save_webp(&self, path: impl AsRef<Path>) -> i64 {
        access(|s| s.save(self.handle, path.as_ref(), 102))
    }
    pub fn save_gif(&self, path: impl AsRef<Path>) -> i64 {
        access(|s| s.save(self.handle, path.as_ref(), 103))
    }

    pub fn save_png(&self, path: impl AsRef<Path>) -> i64 {
        access(|s| s.save(self.handle, path.as_ref(), 0))
    }
    pub fn save_jpeg(&self, path: impl AsRef<Path>, quality: i64) -> i64 {
        if !(1..=100).contains(&quality) {
            return INVALID;
        }
        access(|s| s.save(self.handle, path.as_ref(), quality))
    }

    pub fn inspect(path: impl AsRef<Path>) -> ImageInfo {
        inspect_path(path.as_ref()).unwrap_or_else(ImageInfo::failed)
    }
    pub fn render_svg(source: impl AsRef<str>, width: i64, height: i64) -> Self {
        Self::from_handle(access(|s| s.render_svg(source.as_ref(), width, height)))
    }
    pub fn open_svg(path: impl AsRef<Path>, width: i64, height: i64) -> Self {
        Self::from_handle(access(|s| s.open_svg(path.as_ref(), width, height)))
    }
    pub fn save_with(&self, path: impl AsRef<Path>, options: ImageOptions) -> i64 {
        access(|s| s.save_with(self.handle, path.as_ref(), options))
    }
    pub fn convert(
        source: impl AsRef<Path>,
        destination: impl AsRef<Path>,
        options: ImageOptions,
    ) -> i64 {
        let input = Self::open(source);
        let status = input.status();
        if status != 0 {
            return status;
        }
        let result = input.save_with(destination, options);
        input.close();
        result
    }
    pub fn from_bitmap(bitmap: Bitmap) -> Self {
        Self::from_handle(access(|s| s.copy(bitmap.handle)))
    }
    pub fn to_bitmap(&self) -> Bitmap {
        Bitmap::from_handle(access(|s| s.copy(self.handle)))
    }
    pub fn close(&self) -> i64 {
        access(|s| s.close(self.handle))
    }
}

/// Actual mutable top-down RGBA8 pixel storage. Handle copies alias; copy(),
/// crop(), resize(), composite() and Image conversion allocate independent pixels.
#[derive(Clone, Copy, Debug)]
pub struct Bitmap {
    pub handle: i64,
}
#[allow(non_snake_case)]
impl Bitmap {
    fn from_handle(handle: i64) -> Self {
        Self { handle }
    }
    pub fn new(width: i64, height: i64, rgba: i64) -> Self {
        Self::from_handle(access(|s| s.create(width, height, rgba)))
    }
    pub fn create(width: i64, height: i64, rgba: i64) -> Self {
        Self::new(width, height, rgba)
    }
    pub fn transparent(width: i64, height: i64) -> Self {
        Self::new(width, height, 0)
    }
    pub fn open(path: impl AsRef<Path>) -> Self {
        Self::from_handle(access(|s| s.open(path.as_ref())))
    }
    pub fn from_image(image: Image) -> Self {
        Self::from_handle(access(|s| s.copy(image.handle)))
    }
    pub fn to_image(&self) -> Image {
        Image::from_handle(access(|s| s.copy(self.handle)))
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
    pub fn stride(&self) -> i64 {
        let w = self.width();
        if w < 0 {
            w
        } else {
            w * 4
        }
    }
    pub fn pixel_format(&self) -> i64 {
        let status = self.status();
        if status < 0 {
            status
        } else {
            BitmapFormat::rgba8()
        }
    }
    pub fn byte_length(&self) -> i64 {
        access(|s| s.length(self.handle))
    }
    pub fn get_pixel(&self, x: i64, y: i64) -> i64 {
        access(|s| s.pixel(self.handle, x, y))
    }
    pub fn set_pixel(&self, x: i64, y: i64, rgba: i64) -> i64 {
        access(|s| s.set_pixel(self.handle, x, y, rgba))
    }
    pub fn fill(&self, rgba: i64) -> i64 {
        access(|s| s.fill(self.handle, rgba))
    }
    pub fn fill_rect(&self, x: i64, y: i64, w: i64, h: i64, rgba: i64) -> i64 {
        access(|s| s.bitmap_fill_rect(self.handle, x, y, w, h, rgba))
    }
    pub fn blit(&self, source: Bitmap, x: i64, y: i64) -> i64 {
        access(|s| {
            let (w, h) = (s.width(source.handle)?, s.height(source.handle)?);
            s.bitmap_blit_rect(self.handle, source.handle, [0, 0, w, h, x, y])
        })
    }
    #[allow(clippy::too_many_arguments)]
    pub fn blit_rect(
        &self,
        source: Bitmap,
        sx: i64,
        sy: i64,
        w: i64,
        h: i64,
        dx: i64,
        dy: i64,
    ) -> i64 {
        access(|s| s.bitmap_blit_rect(self.handle, source.handle, [sx, sy, w, h, dx, dy]))
    }
    pub fn blit_image(&self, source: Image, x: i64, y: i64) -> i64 {
        access(|s| {
            let (w, h) = (s.width(source.handle)?, s.height(source.handle)?);
            s.bitmap_blit_rect(self.handle, source.handle, [0, 0, w, h, x, y])
        })
    }
    pub fn copy(&self) -> Self {
        Self::from_handle(access(|s| s.copy(self.handle)))
    }
    pub fn crop(&self, x: i64, y: i64, width: i64, height: i64) -> Self {
        Self::from_handle(access(|s| s.crop(self.handle, x, y, width, height)))
    }
    pub fn resize(&self, width: i64, height: i64, filter: i64) -> Self {
        Self::from_handle(access(|s| s.resize(self.handle, width, height, filter)))
    }
    pub fn composite(&self, other: Bitmap, x: i64, y: i64) -> Self {
        self.composite_with(other, x, y, 1.0)
    }
    pub fn composite_with(&self, other: Bitmap, x: i64, y: i64, opacity: f64) -> Self {
        Self::from_handle(access(|s| {
            s.composite(self.handle, other.handle, x, y, opacity)
        }))
    }
    pub fn save_with(&self, path: impl AsRef<Path>, options: ImageOptions) -> i64 {
        access(|s| s.save_with(self.handle, path.as_ref(), options))
    }
    pub fn save_png(&self, path: impl AsRef<Path>) -> i64 {
        access(|s| s.save(self.handle, path.as_ref(), 0))
    }
    pub fn save_bmp(&self, path: impl AsRef<Path>) -> i64 {
        access(|s| s.save(self.handle, path.as_ref(), 101))
    }
    pub fn save_webp(&self, path: impl AsRef<Path>) -> i64 {
        access(|s| s.save(self.handle, path.as_ref(), 102))
    }
    pub fn save_jpeg(&self, path: impl AsRef<Path>, quality: i64) -> i64 {
        if !(1..=100).contains(&quality) {
            return INVALID;
        }
        access(|s| s.save(self.handle, path.as_ref(), quality))
    }
    pub fn close(&self) -> i64 {
        access(|s| s.close(self.handle))
    }
}

#[cfg(test)]
mod codec_output_bounds {
    use super::*;
    #[test]
    fn capped_writer_rejects_before_growth_even_after_seek() {
        let mut w = CappedOutput::new(16);
        w.write_all(b"abc").unwrap();
        w.seek(SeekFrom::Start(15)).unwrap();
        assert!(w.write_all(b"xy").is_err());
        assert_eq!(w.inner.get_ref(), b"abc");
        assert_eq!(w.finish(Err(CODEC)), Err(LIMIT));
        let mut w = CappedOutput::new(16);
        assert!(w.seek(SeekFrom::Start(17)).is_err());
        assert!(w.inner.get_ref().is_empty());
        assert_eq!(w.finish(Ok(())), Err(LIMIT));
    }
}

#[cfg(test)]
mod bitmap_tests {
    use super::*;
    #[test]
    fn bitmap_overlap_and_independent_image_conversion() {
        let mut images = Images::default();
        let id = images.create(4, 3, 0).unwrap();
        for y in 0..3 {
            for x in 0..4 {
                images.set_pixel(id, x, y, y * 4 + x + 1).unwrap();
            }
        }
        assert_eq!(images.bitmap_blit_rect(id, id, [0, 0, 3, 2, 1, 1]), Ok(0));
        let expected = [[1, 2, 3, 4], [5, 1, 2, 3], [9, 5, 6, 7]];
        for y in 0..3 {
            for x in 0..4 {
                assert_eq!(images.pixel(id, x, y), Ok(expected[y as usize][x as usize]));
            }
        }
        assert_eq!(
            images.bitmap_blit_rect(id, id, [0, 0, 3, 2, i64::MAX, 0]),
            Err(INVALID)
        );
        assert_eq!(images.pixel(id, 1, 1), Ok(1));
        assert_eq!(images.bitmap_fill_rect(id, 0, 0, 1, 2, 0xff00ffff), Ok(0));
        assert_eq!(images.pixel(id, 0, 1), Ok(0xff00ffff));
        assert_eq!(images.bitmap_fill_rect(id, 3, 2, 2, 1, 0), Err(INVALID));
        assert_eq!(images.pixel(id, 3, 2), Ok(7));
        let dst = images.create(4, 3, 0).unwrap();
        assert_eq!(images.bitmap_blit_rect(dst, id, [1, 1, 3, 2, 0, 0]), Ok(0));
        assert_eq!(images.pixel(dst, 0, 0), Ok(1));
        assert_eq!(images.pixel(dst, 2, 1), Ok(7));
        let original = Image::create(2, 2, 0xff0000ff);
        let bitmap = original.to_bitmap();
        assert_eq!(bitmap.stride(), 8);
        assert_eq!(bitmap.pixel_format(), BitmapFormat::rgba8());
        assert_eq!(bitmap.set_pixel(0, 0, 0x0000ffff), 0);
        assert_eq!(original.get_pixel(0, 0), 0xff0000ff);
        let restored = Image::from_bitmap(bitmap);
        let alias = bitmap;
        assert_eq!(bitmap.close(), 0);
        assert_eq!(alias.status(), BAD_HANDLE);
        assert_eq!(restored.get_pixel(0, 0), 0x0000ffff);
        assert_eq!(original.close(), 0);
        assert_eq!(restored.close(), 0);
    }
    #[test]
    fn padded_bitmap_rows_and_invalid_layout_are_checked() {
        let mut s = Images::default();
        // two BGRA rows, four padding bytes per row ignored on import
        let bytes = [
            0, 0, 255, 128, 0, 255, 0, 255, 9, 9, 9, 9, 255, 0, 0, 0, 51, 34, 17, 68, 8, 8, 8, 8,
        ];
        let handle = s
            .bitmap_import(2, 2, 12, BitmapFormat::bgra8(), &bytes)
            .unwrap();
        for (x, y, p) in [
            (0, 0, 0xff000080),
            (1, 0, 0x00ff00ff),
            (0, 1, 0x0000ff00),
            (1, 1, 0x11223344),
        ] {
            assert_eq!(s.pixel(handle, x, y), Ok(p));
        }
        let mut rgba = [99u8; 25];
        assert_eq!(
            s.bitmap_read(handle, 12, BitmapFormat::rgba8(), &mut rgba),
            Ok(24)
        );
        assert_eq!(&rgba[..12], &[255, 0, 0, 128, 0, 255, 0, 255, 0, 0, 0, 0]);
        assert_eq!(&rgba[12..], &[0, 0, 255, 0, 17, 34, 51, 68, 0, 0, 0, 0, 99]);
        let mut rgb = [99u8; 16];
        assert_eq!(
            s.bitmap_read(handle, 8, BitmapFormat::rgb24(), &mut rgb),
            Ok(16)
        );
        assert_eq!(&rgb[..8], &[255, 0, 0, 0, 255, 0, 0, 0]);
        let opaque = s
            .bitmap_import(2, 2, 8, BitmapFormat::rgb24(), &rgb)
            .unwrap();
        assert_eq!(s.pixel(opaque, 0, 0), Ok(0xff0000ff));
        assert_eq!(s.pixel(opaque, 0, 1), Ok(0x0000ffff));
        let mut gray = [99u8; 6];
        assert_eq!(
            s.bitmap_read(handle, 3, BitmapFormat::gray8(), &mut gray),
            Ok(6)
        );
        assert_eq!(&gray[..3], &[77, 149, 0]);
        let gray_img = s
            .bitmap_import(2, 2, 3, BitmapFormat::gray8(), &gray)
            .unwrap();
        assert_eq!(s.pixel(gray_img, 0, 0), Ok(0x4d4d4dff));
        let mut short = [77u8; 7];
        assert_eq!(
            s.bitmap_read(handle, 8, BitmapFormat::rgba8(), &mut short),
            Err(CAPACITY)
        );
        assert_eq!(short, [77; 7]);
        let mut untouched = [42u8; 24];
        assert_eq!(
            s.bitmap_read(handle, 7, BitmapFormat::rgba8(), &mut untouched),
            Err(INVALID)
        );
        assert_eq!(untouched, [42; 24]);
        assert_eq!(
            s.bitmap_write(handle, 8, BitmapFormat::rgba8(), &short),
            Err(INVALID)
        );
        assert_eq!(s.pixel(handle, 0, 0), Ok(0xff000080));
        assert_eq!(
            s.bitmap_import(2, 2, i64::MAX, BitmapFormat::rgba8(), &bytes),
            Err(LIMIT)
        );
        assert_eq!(s.bitmap_import(2, 2, 8, 99, &bytes), Err(INVALID));
        assert_eq!(
            s.bitmap_write(handle, 8, BitmapFormat::rgb24(), &rgb),
            Ok(16)
        );
        assert_eq!(s.pixel(handle, 0, 0), Ok(0xff0000ff));
    }
}
