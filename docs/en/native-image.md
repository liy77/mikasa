# Image manipulation (@image)

[Português (Brasil)](../pt-br/native-image.md)

The managed Image class stores checked RGBA8 pixels in real host memory and uses image-rs 0.25.10 for PNG/JPEG decoding, encoding and image operations. The same class interface for file and pixel operations works in the Astra VM, owned VM, optional JIT, service-backed native PE/ELF AOT and Rust transpiler. It does not launch external programs, invoke a VM from native code or pretend to execute GPU work.

## Quickstart

```mika
import { Image } from @image

func main() {
    original = Image::open("input.png")
    if original.valid() {
        preview = original.resize(256,256,4)
        if preview.valid() {
            println(preview.savePng("preview.png"))
            preview.close()
        }
        original.close()
    }
}
```

Run trusted source with `mikasa run --services main.mika`
on supported x86-64 hosts. In the VM use `mikasa run --backend vm main.mika`; for Rust use `mikasa run --backend rust main.mika`. The [portable fixture](../../examples/native/image_manipulation.mika) creates, changes, saves and reloads actual PNG/JPEG files and checks exact lossless pixels.

## Image methods

Pixels are integers `0..4294967295` holding `0xRRGGBBAA` (red, green, blue, alpha in byte order). Coordinate origin is the top-left, and each coordinate is zero-based. The file reader accepts real PNG or JPEG by magic bytes, not file extension; PNG preserves alpha and JPEG explicitly discards alpha on save. No EXIF orientation or ICC colour-profile conversion is promised. JPEG compression is lossy.

| Method | Meaning |
| --- | --- |
| `Image::create(width,height,rgba)` | New filled RGBA8 image |
| `Image::open(path)` | Decode PNG/JPEG from a regular file |
| `status()`, `valid()` | 0 for live handle, negative error otherwise; bool shorthand |
| `width()`, `height()`, `byteLength()` | Dimensions and RGBA byte count |
| `getPixel(x,y)`, `setPixel(x,y,rgba)` | Checked packed pixel read/write |
| `fill(rgba)` | Fill existing image |
| `copy()` | Independent image copy |
| `resize(width,height,filter)` | New resampled image: 0 nearest, 1 triangle, 2 Catmull-Rom, 3 Gaussian, 4 Lanczos3 |
| `crop(x,y,width,height)` | New image; full rectangle must be inside the input |
| `flipHorizontal()`, `flipVertical()` | New reflected image |
| `rotate90()`, `rotate180()`, `rotate270()` | New image rotated clockwise |
| `grayscale()` | New image using integer luma (77R+150G+29B+128)/256, preserving alpha |
| `invert()` | New image with RGB inverted and alpha preserved |
| `savePng(path)`, `saveJpeg(path,quality)` | Write real files; quality 1–100; 0 on success |
| `close()` | Release the host image; every copy of this handle becomes invalid |

A copied handle aliases its original resource; `copy()` explicitly clones pixels. Transform methods return independent handles and never mutate the original. Each must be closed when finished. Errors are negative: -2 invalid/stale handle, -3 invalid argument or bounds, -5 I/O failure, -6 output capacity, -9 resource limit, -10 unsupported/invalid codec data. Invalid creation produces a handle carrying the error; use `status()` before further calls. Maximum dimension 4096, 64 live images and 128 MiB aggregate resident RGBA data; encoded input/output bounded to 80 MiB. Decoding checks dimensions and decoder allocation limits before expanding image data. File writes encode first, then replace the destination contents; I/O failure is not an atomic replacement. Native managed services are not a sandbox; execute trusted code.

## Binary buffers (Astra)

On Astra VM, owned VM, optional JIT and service-backed native AOT, the same class also exposes managed [Buffer](native_services_buffer.md) operations. The Rust module currently supports the file/pixel/transform API, not the Astra byte-bank Buffer methods.

```mika
import { Image } from @image
import { Buffer } from @buffer

func main() {
    raw = Buffer::fromBytes([255,0,0,255,0,0,255,255])
    image = Image::fromRgba(2,1,raw)
    png = Buffer::alloc(4096)
    println(image.encode(png,0))
    again = Image::decode(png)
    println(again.getPixel(1,0))
    again.close()
    image.close()
    png.free()
    raw.free()
}
```

`fromRgba(width,height,data)` requires exactly width*height*4 row-major bytes. `decode(data)` consumes PNG/JPEG bytes. `readRgba(output,offset)` and `writeRgba(input,offset)` transfer exactly the buffer length at the image's byte offset (arbitrary byte boundaries allowed); an out-of-range request fails before mutation. `encode(output,format)` writes PNG for format 0 or JPEG at quality 1–100, returning exact bytes written and truncating the output Buffer to that length only on success. On insufficient capacity the Buffer is unchanged. The shared Buffer pool is smaller than the image limit; large images can be read/written in chunks or saved directly to disk.

## Raw ABI (Astra only)

These lower-level exports take checked bank byte offsets/lengths and image handles; prefer the managed methods above.

- `image_create(w,h,rgba)`, `image_width(handle)`, `image_height(handle)`, `image_length(handle)`, `image_status(handle)`, `image_close(handle)`
- `image_get_pixel(handle,x,y)`, `image_set_pixel(handle,x,y,rgba)`, `image_fill(handle,rgba)`, `image_copy(handle)`
- `image_resize(handle,w,h,filter)`, `image_crop(handle,descriptor)` (descriptor = four little-endian i64 values x,y,w,h), `image_transform(handle,op)` (0 horizontal, 1 vertical, 2/3/4 rotate 90/180/270, 5 grayscale, 6 invert)
- `image_open(path,length)`, `image_save(handle,path,length,format)`
- `image_from_rgba(w,h,data,length)`, `image_read_rgba(handle,offset,output,length)`, `image_write_rgba(handle,offset,input,length)`, `image_decode(input,length)`, `image_encode(handle,output,capacity,format)`

## Performance

The image engine performs pixel transforms and codecs in compiled Rust host code shared by all routes. Native guest code crosses the service ABI once per bulk operation; use resize, crop, fill and byte-buffer transfers rather than per-pixel broker round trips for large images. The engine uses real image-rs filters, not simulated results. Image-specific speedup against another implementation has not been established; compare exact dimensions, filters, input/output format and actual timing before claiming a performance advantage.
