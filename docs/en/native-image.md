# Image manipulation (@image)

[Português (Brasil)](../pt-br/native-image.md)

The managed Image class stores checked RGBA8 pixels in real host memory and uses image-rs 0.25.10 for PNG/JPEG/BMP/WebP/GIF/TIFF/QOI decoding, encoding and image operations. The same class interface for file and pixel operations works in the Astra VM, owned VM, optional JIT, service-backed native PE/ELF AOT and Rust transpiler. It does not launch external programs, invoke a VM from native code or pretend to execute GPU work.

## Visual example with real codecs

The [reproducible fixture](https://github.com/liy77/mikasa/blob/main/examples/native/image_codec_showcase.mika) rasterizes a local 320 × 180 SVG and writes five formats. These previews are the actual encoded files, not a simulation; the sizes apply only to this fixture. The checkerboard shows transparency; JPEG discards alpha.

![Actual SVG to PNG, JPEG, WebP, TIFF and QOI output](https://liy77.github.io/mikasa/assets/native-image-codec-showcase.png)

[Size and SHA-256 receipt](https://github.com/liy77/mikasa/blob/main/docs/image-codec-showcase.json).


## Quickstart

```mika
import { Image } from @image

func main() {
    original = Image::open("input.png")
    if original.valid() {
        preview = original.resize(256,256,4)
        if preview.valid() {
            println(preview.save_png("preview.png"))
            preview.close()
        }
        original.close()
    }
}
```

Run trusted source with `mikasa run --services main.mika`
on supported x86-64 hosts. In the VM use `mikasa run --backend vm main.mika`; for Rust use `mikasa run --backend rust main.mika`. The [portable fixture](../../examples/native/image_manipulation.mika) creates, changes, saves and reloads actual PNG/JPEG files and checks exact lossless pixels.

## Image methods

Pixels are integers `0..4294967295` holding `0xRRGGBBAA` (red, green, blue, alpha in byte order). Coordinate origin is the top-left, and each coordinate is zero-based. The file reader recognizes actual format magic bytes, not file extension; PNG and lossless WebP preserve alpha and JPEG explicitly discards alpha on save. No EXIF orientation or ICC colour-profile conversion is promised. JPEG compression is lossy.

| Method | Meaning |
| --- | --- |
| `Image::create(width,height,rgba)` | New filled RGBA8 image |
| `Image::open(path)` | Decode PNG/JPEG/BMP/WebP/GIF/TIFF/QOI from a regular file |
| `status()`, `valid()` | 0 for live handle, negative error otherwise; bool shorthand |
| `width()`, `height()`, `byte_length()` | Dimensions and RGBA byte count |
| `get_pixel(x,y)`, `set_pixel(x,y,rgba)` | Checked packed pixel read/write |
| `fill(rgba)` | Fill existing image |
| `copy()` | Independent image copy |
| `resize(width,height,filter)` | New resampled image: 0 nearest, 1 triangle, 2 Catmull-Rom, 3 Gaussian, 4 Lanczos3 |
| `crop(x,y,width,height)` | New image; full rectangle must be inside the input |
| `flip_horizontal()`, `flip_vertical()` | New reflected image |
| `rotate90()`, `rotate180()`, `rotate270()` | New image rotated clockwise |
| `grayscale()` | New image using integer luma (77R+150G+29B+128)/256, preserving alpha |
| `invert()` | New image with RGB inverted and alpha preserved |
| `save_png(path)`, `save_jpeg(path,quality)` | Write real files; quality 1–100; 0 on success |
| `close()` | Release the host image; every copy of this handle becomes invalid |

A copied handle aliases its original resource; `copy()` explicitly clones pixels. Transform methods return independent handles and never mutate the original. Each must be closed when finished. Errors are negative: -2 invalid/stale handle, -3 invalid argument or bounds, -5 I/O failure, -6 output capacity, -9 resource limit, -10 unsupported/invalid codec data. Invalid creation produces a handle carrying the error; use `status()` before further calls. Maximum dimension 4096, 64 live images and 128 MiB aggregate resident RGBA data; encoded input/output bounded to 80 MiB. Decoding checks dimensions and decoder allocation limits before expanding image data. File writes encode first, then replace the destination contents; I/O failure is not an atomic replacement. Native managed services are not a sandbox; execute trusted code.

## Advanced operations: Jimp-style editing

All editing methods return independent images. This allows reusable pipelines and multiple image handles rather than modifying an implicit global image. `set_pixel`, `fill` and `write_rgba` are the deliberate in-place exceptions. Check `valid()` and close each intermediate when no longer needed.

```mika
import { Image } from @image

func main() {
    original = Image::create(64,64,4278190335)
    logo = Image::create(12,12,4294967295)
    mask = Image::create(64,64,4294967295)
    softened = original.blur(3)
    tilted = softened.rotate(12.5)
    framed = tilted.contain(64,64)
    masked = framed.mask(mask)
    composed = masked.composite_with(logo,8,8,0.75)
    adjusted = composed.contrast(0.2)
    if adjusted.valid() {
        println(adjusted.save_webp("edited.webp"))
    }
    adjusted.close()
    composed.close()
    masked.close()
    framed.close()
    tilted.close()
    softened.close()
    mask.close()
    logo.close()
    original.close()
}
```

| Method | Operation and accepted ranges |
| --- | --- |
| `blur(radius)` | Fast separable edge-clamped box blur, radius 0-64 pixels |
| `gaussian(sigma)` | Real Gaussian filter, sigma 0.0-32.0 pixels |
| `rotate(degrees)` | Clockwise arbitrary angle, expands canvas, bilinear interpolation and transparent fill |
| `rotate_with(degrees,filter,fill)` | Rotation filter 0 nearest, 1 bilinear; fill is packed RGBA |
| `mask(other)`, `mask_at(other,x,y)` | Multiply source alpha by the other image's BT.601 luma and alpha; origin (0,0) for mask |
| `mask_alpha(other)`, `mask_alpha_at(other,x,y)` | Multiply source alpha by mask alpha alone |
| `composite(other,x,y)`, `composite_with(other,x,y,opacity)` | Source-over compositing; default opacity 1.0, accepted 0.0-1.0 |
| `brightness(amount)`, `contrast(amount)` | RGB adjustment, amount -1.0 to 1.0; zero neutral |
| `opacity(amount)` | Multiply alpha, amount 0.0-1.0 |
| `sepia()`, `threshold(level)` | Sepia RGB matrix or binary luma threshold, level 0-255 |
| `pixelate(block)` | Alpha-weighted block average, block size 1-256 |
| `sharpen(amount)` | Four-neighbor edge-clamped sharpening, amount 0.0-4.0 |
| `tint(rgba,amount)` | Interpolate RGB toward tint RGB, amount 0.0-1.0; original alpha preserved |
| `contain(width,height)`, `contain_with(width,height,filter,fill)` | Fit aspect ratio in the requested canvas; default Lanczos3 and transparent centered letterbox |
| `cover(width,height)`, `cover_with(width,height,filter)` | Center-crop to target aspect then resize; default Lanczos3 |

Rotation uses the image center, expands the bounding canvas, and preserves exact pixel bytes for multiples of 90 degrees. Non-quadrant interpolation and blur use premultiplied-alpha filtering to avoid transparent colored fringes; the fast blur rounds each separable pass to byte precision. Filtered resize also uses premultiplied alpha; nearest keeps exact bytes. Composition and mask placement can be negative and are clipped to the overlap; outside the overlap stays unchanged. A mask's black pixels remove alpha, white opaque pixels keep alpha, and intermediate values scale it. `mask_alpha` ignores mask RGB. Composition performs straight-alpha source-over with real opacity. Brightness moves RGB toward white or black; contrast is centered at 128. Color operations preserve alpha except explicit opacity and masking.

`contain` centers the fitted image on the requested fill, with the layer drawn source-over that fill. `cover` center-crops before resizing, avoiding huge temporary intermediate canvases when aspect ratios differ. All output dimensions obey the same 4096-pixel and aggregate image limits. Floating parameters must be finite; invalid ranges return an invalid handle, not partially modified input. The [advanced fixture](../../examples/native/image_advanced.mika) checks exact pixels, alpha, real output files and range failures on the same Image API.

## Additional formats

PNG and lossless WebP preserve RGBA, and BMP writes 32-bit V4 RGBA (other BMP readers may ignore alpha). JPEG discards alpha and uses quality 1-100. GIF is a single static palette image; decoding an animated file reads only the first image, and writing GIF quantizes colors/transparency without preserving animation. The class does not implement animation timelines, color profiles, EXIF orientation, or arbitrary plugin scripts.

- `save_bmp(path)`, `save_webp(path)` (lossless VP8L), `save_gif(path)` (static).
- `Image::open(path)` and `Image::decode(buffer)` recognize genuine PNG, JPEG, BMP, WebP, GIF, TIFF and QOI magic bytes. Formats other than these return -10.
- `encode(buffer,format)` uses 0 PNG, 1-100 JPEG quality, 101 BMP, 102 lossless WebP, 103 static GIF. Capacity errors leave the target buffer unchanged.



## Typed codec settings, metadata and safe SVG

```mika
import { Image, ImageOptions, ImageInfo, PngFilter, JpegSampling } from @image
func main() {
    art = Image::render_svg("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"80\" height=\"40\"><rect width=\"40\" height=\"40\" fill=\"#2563eb\"/></svg>", 80, 40)
    if art.valid() {
        println(art.save_with("art.png", ImageOptions::png(9, PngFilter::paeth(), true)))
        println(art.save_with("art.jpg", ImageOptions::jpeg(90, true, JpegSampling::s420())))
        println(art.save_with("art.webp", ImageOptions::webp_lossless()))
        info = Image::inspect("art.png")
        if info.ok() {
            println(info.width())
            println(info.height())
            println(info.has_alpha())
            println(info.encoded_bytes())
        }
        art.close()
    }
}
```

| Typed options | Real behavior |
| --- | --- |
| `ImageOptions::png(level, filter, alpha)` | DEFLATE 0 (uncompressed), 1–9; choose adaptive, none, sub, up, average or Paeth via `PngFilter`. true writes RGBA, false discards alpha (no compositing). |
| `ImageOptions::jpeg(quality, progressive, sampling)` | Quality 1–100; progressive or baseline; `JpegSampling::s444()`, `s422()`, `s420()` specify actual chroma sampling. JPEG discards alpha; legacy save_jpeg retains its original encoder. |
| `ImageOptions::webp_lossless()` | Lossless VP8L RGBA. Lossy WebP quality is **not implemented** by the selected encoder; there is no ignored quality flag. |
| `ImageOptions::bmp()`, `gif()`, `tiff()`, `qoi()` | Real BMP RGBA, single static quantized GIF, TIFF RGBA, and lossless QOI RGBA. No GIF animation or multi-page TIFF API. |
| `image.save_with(path, options)` | Encode first, then write; invalid options do not truncate an existing output. |
| `image.encode_with(buffer, options)` | Astra Buffer route only; returns bytes written and truncates buffer only after success. |
| `Image::convert(input, output, options)` | Open actual raster input, save with requested codec, close the temporary image. Use normal resize/crop/contain/cover first for geometry changes. |
| `Image::inspect(path)` | Decoder-reported source width, height, format, alpha, channels, bits-per-pixel, encoded bytes, and ICC/EXIF payload byte counts. |

`ImageInfo` exposes `ok()`, `status()`, `width()`, `height()`, `format()`, `has_alpha()`, `channel_count()`, `bits_per_pixel()`, `encoded_bytes()`, `icc_bytes()`, `exif_bytes()`. Compare format to `ImageFormatId::png()`, `jpeg()`, `webp()`, `bmp()`, `gif()`, `svg()`, `tiff()`, or `qoi()`. Inspection reads bounded input and validates dimensions without materializing RGBA pixels; ICC and EXIF counts depend on what the decoder exposes. It does not interpret orientation, edit metadata, or convert color profiles. Re-encoding discards metadata.

JPEG options use jpeg-encoder 0.7.1; PNG and other raster formats use image-rs 0.25.10. SVG uses resvg/usvg 0.51.0 without default raster, text, system-font or compressed SVG support. `Image::render_svg(source,width,height)` and `Image::open_svg(path,width,height)` render a **static vector subset** (basic geometry, paths, fills, gradients, clipping) into a transparent centered RGBA canvas, preserving aspect ratio. SVG is explicitly rasterized, not passed to an external process or browser. The initial XML source is bounded to 256 KiB, 4,096 elements, 48 nested levels and 64 attributes per element; output obeys the existing dimension and resident-image limits plus a 4,194,304-pixel SVG cap, at most three nested isolated groups, and at most 32 non-nested clip paths. DTD, processing instructions, scripts, styles, event handlers, external href/xlink, data URIs, external images, fonts/text, foreignObject, filters, masks, patterns, use, and markers are refused (not silently fetched); the renderer's two resource resolvers always return none. This is a constrained parser, not an OS sandbox or support for arbitrary active SVG. `Image::open()` continues to decode raster files; SVG requires explicit render/open_svg. No SVG writing, DOM or animation.

The codec output writer caps writes and seeks at 80 MiB before growing its buffer, including TIFF. This limits encoded output, not the codec provider’s transient process memory. The portable file/options/SVG API is implemented in the shared VM, owned VM, JIT, service-backed native AOT and generated Rust imaging engine. Buffer methods remain Astra-only. The [codec fixture](../../examples/native/image_codecs.mika) exercises real format files, alpha, dimensions, conversion, invalid settings and SVG rejection.


## Binary buffers (Astra)

On Astra VM, owned VM, optional JIT and service-backed native AOT, the same class also exposes managed [Buffer](native_services_buffer.md) operations. The Rust module currently supports the file/pixel/transform API, not the Astra byte-bank Buffer methods.

```mika
import { Image } from @image
import { Buffer } from @buffer

func main() {
    raw = Buffer::from_bytes([255,0,0,255,0,0,255,255])
    image = Image::from_rgba(2,1,raw)
    png = Buffer::alloc(4096)
    println(image.encode(png,0))
    again = Image::decode(png)
    println(again.get_pixel(1,0))
    again.close()
    image.close()
    png.free()
    raw.free()
}
```

`from_rgba(width,height,data)` requires exactly width*height*4 row-major bytes. `decode(data)` consumes PNG/JPEG/BMP/WebP/GIF/TIFF/QOI bytes. `read_rgba(output,offset)` and `write_rgba(input,offset)` transfer exactly the buffer length at the image's byte offset (arbitrary byte boundaries allowed); an out-of-range request fails before mutation. `encode(output,format)` writes PNG for format 0 or JPEG at quality 1–100, returning exact bytes written and truncating the output Buffer to that length only on success. On insufficient capacity the Buffer is unchanged. The shared Buffer pool is smaller than the image limit; large images can be read/written in chunks or saved directly to disk.

`open_fit(path,side)` opens a photo of any usual camera size, turned the way it was taken and at most `side` wide and high.

## Bitmap: mutable raster pixels

`Bitmap` is **top-down, straight-alpha RGBA8 pixel storage**, not the **BMP** encoded file format. BMP is a file codec; Bitmap can open or save PNG, BMP, JPEG, WebP and other supported raster codecs. Internal rows are contiguous with four bytes per pixel and no padding, so `stride() == width() * 4`. Packed pixels use `0xRRGGBBAA`.

```mika
import { Bitmap, BitmapFormat, Image, ImageOptions, PngFilter } from @image

func main() {
    canvas = Bitmap::transparent(320, 180)
    canvas.fill_rect(16, 16, 120, 80, 4278190335)
    stamp = Bitmap::new(24, 24, 65535)
    canvas.blit(stamp, 30, 30)
    println(canvas.stride())
    println(canvas.pixel_format() == BitmapFormat::rgba8())
    image = canvas.to_image()
    println(image.save_with("bitmap.png", ImageOptions::png(9, PngFilter::adaptive(), true)))
    stamp.close()
    canvas.close()
    image.close()
}
```

| Portable API | Behavior |
| --- | --- |
| `Bitmap::new(width,height,rgba)`, `create(...)`, `transparent(width,height)` | Create filled or transparent pixels. |
| `Bitmap::open(path)` | Decode raster using the same Image engine; not limited to BMP. |
| `width()`, `height()`, `stride()`, `byte_length()`, `pixel_format()` | Dimensions, bytes per row, total bytes and canonical RGBA8 format. |
| `get_pixel(x,y)`, `set_pixel(x,y,rgba)`, `fill(rgba)`, `fill_rect(x,y,w,h,rgba)` | Zero-based pixels and fully in-bounds rectangles; invalid arguments fail before mutation. |
| `blit(source,x,y)`, `blit_rect(source,sx,sy,w,h,dx,dy)`, `blit_image(image,x,y)` | Overwrite exact RGBA bytes (including alpha). Source and destination must both fit; overlapping self-blits preserve the original source rectangle. |
| `composite(other,x,y)`, `composite_with(other,x,y,opacity)` | New source-over blended Bitmap with edge clipping; original unchanged. |
| `copy()`, `crop(x,y,w,h)`, `resize(w,h,filter)` | New independent Bitmap. |
| `Bitmap::from_image(image)`, `Bitmap.to_image()`, `Image::from_bitmap(bitmap)`, `Image.to_bitmap()` | **Copy pixels** into an independent resource; closing one does not close the other. |
| `save_with(path,options)`, `save_png(path)`, `save_bmp(path)`, `save_webp(path)`, `save_jpeg(path,quality)` | Encode real files using supported codecs and options. |
| `status()`, `valid()`, `close()` | Status 0 when valid; closing invalidates this token and its aliases. |

Copying a Bitmap variable aliases the same resource. Use `copy()` or an Image/Bitmap conversion for independent storage. Both types share the existing limits: 4096 pixels per axis, 128 MiB aggregate resident pixel data, and 64 live images/bitmaps per execution. BMP encoded row padding is unrelated to Bitmap's in-memory stride. The portable API is implemented in VM, owned VM, JIT, hosted native AOT, and generated Rust.

### Buffer import and export (Astra)

```mika
import { Bitmap, BitmapFormat } from @image
import { Buffer } from @buffer

func main() {
    data = Buffer::from_bytes([0,0,255,128, 0,255,0,255, 0,0,0,0])
    bitmap = Bitmap::from_buffer(2,1,12,BitmapFormat::bgra8(),data)
    println(bitmap.get_pixel(0,0))
    output = Buffer::alloc(8)
    println(bitmap.read_pixels(output,8,BitmapFormat::rgba8()))
    bitmap.close()
    data.free()
    output.free()
}
```

Supported transfer layouts: `BitmapFormat::rgba8()` (4 bytes/pixel), `bgra8()` (4), `rgb24()` (3, alpha becomes 255 when imported), and `gray8()` (1, rounded integer luma (77R+150G+29B)/256; alpha 255 when imported). `bytes_per_pixel(format)` returns the count or -3 when invalid. Supplied stride must be at least width × bytes/pixel; required length is checked stride × height, bounded to 80 MiB. Rows are top-down; input padding is ignored; output row padding is zeroed.

`Bitmap::from_buffer(w,h,stride,format,input)` and `write_pixels(input,stride,format)` require exact length. `read_pixels(output,stride,format)` requires capacity, returns bytes written including padding, preserves bytes after that length, and does not truncate the Buffer. Capacity shortage is -6 without a write; invalid layout/rectangle is -3 without mutation. `read_rgba(buffer,offset)` and `write_rgba(buffer,offset)` transfer bounded portions of the internal RGBA8 bytes. Astra's managed Buffer pool is smaller than the image limit; use chunked RGBA transfer or file codecs for large rasters. Buffer methods are Astra-only (VM/owned/JIT/hosted AOT); the portable pixel, rectangle and file methods also work in generated Rust.

[Portable Bitmap fixture](../../examples/native/image_bitmap.mika) and [padded Buffer fixture](../../examples/native/image_bitmap_buffers.mika).


## Raw ABI (Astra only)

These lower-level exports take checked bank byte offsets/lengths and image handles; prefer the managed methods above.

- `image_create(w,h,rgba)`, `image_width(handle)`, `image_height(handle)`, `image_length(handle)`, `image_status(handle)`, `image_close(handle)`
- `image_get_pixel(handle,x,y)`, `image_set_pixel(handle,x,y,rgba)`, `image_fill(handle,rgba)`, `image_copy(handle)`
- `image_resize(handle,w,h,filter)`, `image_crop(handle,descriptor)` (descriptor = four little-endian i64 values x,y,w,h), `image_transform(handle,op)` (0 horizontal, 1 vertical, 2/3/4 rotate 90/180/270, 5 grayscale, 6 invert)
- `image_open(path,length)`, `image_save(handle,path,length,format)`
- `image_from_rgba(w,h,data,length)`, `image_read_rgba(handle,offset,output,length)`, `image_write_rgba(handle,offset,input,length)`, `image_decode(input,length)`, `image_encode(handle,output,capacity,format)`

- `image_blur(handle,radius)`, `image_gaussian(handle,sigma_bits)`, `image_rotate(handle,degrees_bits,filter,fill)`
- `image_composite(handle,descriptor)` (other handle, x, y, opacity bits), `image_mask(handle,mask,x,y)`, `image_mask_alpha(handle,mask,x,y)`
- `image_brightness(handle,amount_bits)`, `image_contrast(handle,amount_bits)`, `image_opacity(handle,amount_bits)`, `image_sepia(handle)`, `image_threshold(handle,level)`, `image_pixelate(handle,block)`, `image_sharpen(handle,amount_bits)`, `image_tint(handle,rgba,amount_bits)`
- `image_contain(handle,descriptor)` (width, height, filter, fill), `image_cover(handle,width,height,filter)`

Bits arguments are IEEE f64 bit patterns in i64; descriptors are four little-endian i64 words.

## Performance

The image engine performs pixel transforms and codecs in compiled Rust host code shared by all routes. Box blur uses two sliding-sum passes O(pixels), without radius-proportional per-pixel work. Gaussian filtering is more expensive; use blur when speed matters. Native guest code crosses the service ABI once per bulk operation; use resize, crop, fill and byte-buffer transfers rather than per-pixel broker round trips for large images. The engine uses real image-rs filters, not simulated results. Image-specific speedup against another implementation has not been established; compare exact dimensions, filters, input/output format and actual timing before claiming a performance advantage.

### Tonal adjustments and channel extraction

These operations create an independent image: the original pixels and handle
are unchanged. These four methods are in the native SDK; the current WebAssembly playground does not expose them. They run through the native image engine (service-backed AOT,
VM, owned VM, JIT, and the generated Rust backend share this implementation).
Check the new handle before use and close it when done.

| Method | Behavior |
| --- | --- |
| `image.gamma(gamma)` | 0.1–10.0, finite; RGB mapping `round(255 * (channel / 255)^(1/gamma))`. Greater than 1 lightens midtones. |
| `image.levels(low,high)` | Integer endpoints 0–255, low < high. Clamps and linearly maps that range to 0–255. |
| `image.channel(channel)` | 0 red, 1 green, 2 blue, 3 alpha, 4 luma; outputs opaque grayscale for inspection. |
| `image.equalize_rgb()` | Per-channel histogram equalization; constant channels stay unchanged, and transparent pixel RGB values participate in the histogram. |

Gamma, levels and equalization preserve the alpha samples exactly. Gamma and
levels build one 256-entry lookup table; equalization uses three bounded
histograms and lookup tables, followed by a linear pixel pass (no per-pixel
transcendental operations or repeated image-sized allocations). The existing
image handle and resource limits still apply. Invalid arguments return a
negative status; no partially processed image is returned.

```mika
import { Image } from @image
func main() {
    source = Image::open("input.png")
    if !source.valid() { return }
    corrected = source.gamma(1.4)
    if corrected.valid() {
        println(corrected.save_png("corrected.png"))
        _close = corrected.close()
    }
    _close = source.close()
}
```

See the [advanced image and PDF fixture](../../examples/native/image_pdf_advanced.mika)
for exact pixel and PDF drawing assertions.
