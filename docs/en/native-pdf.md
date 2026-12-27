# PDF documents (@pdf)

[Português (Brasil)](../pt-br/native-pdf.md)

`PdfDocument` creates, reads and composes real PDF documents in native Rust code using lopdf 0.38; no external PDF engine, browser or subprocess is invoked. Its managed methods are shared on Astra VM, owned VM, optional JIT, native PE/ELF with services and generated Rust. Freestanding native binaries without services cannot use this library.

## Quickstart

```mika
import { PdfDocument } from @pdf

func main() {
    doc = PdfDocument::create()
    page = doc.add_page(595,842)
    _title = doc.set_title("Quarterly report")
    _text = doc.text(page,40,790,24,"Mikasa PDF")
    _line = doc.line(page,40,775,555,775,2,255)
    _rect = doc.rect(page,40,700,100,40,16711680,true)
    println(doc.save("report.pdf"))
    _closed = doc.close()
    read = PdfDocument::open("report.pdf")
    println(read.page_count())
    println(read.extract_text(1))
    _read_closed = read.close()
}
```

Run using `mikasa run --services main.mika` (native service-backed compilation), `mikasa run --backend vm main.mika`, or `mikasa build --backend rust main.mika`. The full fixture is in `examples/native/pdf_documents.mika`.

## API

| Method | Result |
| --- | --- |
| `PdfDocument::create()` / `PdfDocument::open(path)` | New independent document token; check `valid()` before use. |
| `status()` / `valid()` / `close()` | Status code, validity and explicit resource release. Copies alias the same token; after closing, all aliases become invalid. |
| `add_page(width,height)` | 1-based page number or negative status; dimensions in points. New documents only. |
| `page_count()` / `page_width(page)` / `page_height(page)` | Count and rounded unrotated MediaBox size in points. |
| `text(page,x,y,size,value)` | Black Helvetica text. Coordinates in points from the bottom-left. |
| `text_color(page,x,y,size,color,value)` | Same text with 24-bit RGB color (`0xRRGGBB`). |
| `line(page,x1,y1,x2,y2,width,color)` | Draw a stroked line. |
| `rect(page,x,y,width,height,color,fill)` | Fill or stroke a rectangle. |
| `image(page,x,y,width,height,path)` | Decode PNG/JPEG, place real RGB image at requested size; alpha is flattened on white. |
| `set_metadata(key,value)` / `metadata(key)` / `metadata_length(key)` | Set and read metadata. Keys: `0` title, `1` author, `2` subject, `3` keywords, `4` creator, `5` producer. |
| `set_title(value)` / `set_author(value)` / `title()` / `author()` | Convenient metadata helpers. |
| `text_length(page)` / `extract_text(page)` | Length in UTF-8 bytes and actual extracted text. Empty returned string on failure; length gives the precise negative status. |
| `split(first,last)` | Inclusive 1-based page range in a new document. |
| `merge(other)` | New independent document consisting of self's pages followed by other's pages. |
| `save(path)` | Write valid PDF bytes; returns `0` or negative status. |

Creation and graphics methods return `0` on success except `add_page`, which returns its positive page number. `open`, `split` and `merge` produce read-only content documents that can be read, saved, split or merged, but cannot be mutated with drawing or metadata setters. The original sources stay unchanged. Merged/split documents copy plain page resources and inherited MediaBox/CropBox/Rotate; they use a fresh catalog and metadata. Forms, tagged structure, optional content, page annotations and page actions are rejected; bookmarks, document-level links, signatures and other catalog-level features are not preserved. Not a general-purpose lossless PDF editor or sanitizer. Saving rewrites the PDF and can invalidate digital signatures.

## Encoding, limits and errors

Helvetica uses the PDF WinAnsi repertoire (Latin-script accents including Portuguese, most Western punctuation). Characters outside that repertoire return `-7`, rather than emitting corrupt text. For new lines call `text` at different coordinates. Metadata strings use PDF text encoding, with a UTF-16BE BOM for Unicode. Text extraction depends on the original PDF's font encoding and available mappings: no OCR, scanned-image extraction, guaranteed reading order or layout reconstruction, encrypted PDFs, rendering, or font embedding. Only trusted local PDF files should be opened: file-size and post-parse resource bounds do not turn a third-party PDF decompressor into a sandbox.

At most 16 active documents, 256 pages per document, 8,192 objects per document, 16 MiB input/output file size, bounded stream storage, 256 KiB per text transfer, and 4 KiB metadata/path. PNG/JPEG input images have maximum 2048×2048 dimensions. Page size is 1–14,400 points. The status codes are `-2` stale handle, `-3` invalid argument, `-4` file/host I/O error, `-5` malformed PDF/codec failure, `-6` resource limit, `-7` unsupported feature/character, `-9` insufficient bank capacity. A missing metadata field returns an error from `metadata_length`. Always check status, and close each document when done.

## Raw Astra bank API

The managed class is recommended; the raw token wrappers below are Astra-only.

```mika
func int pdf_create()
func int pdf_status(handle: int)
func int pdf_close(handle: int)
```

## Vector ellipses, circles and metadata helpers

`doc.ellipse(page,cx,cy,rx,ry,color,fill)` and
`doc.circle(page,cx,cy,radius,color,fill)` draw closed, resolution-independent
paths using four cubic Bézier segments (the conventional circle approximation).
Center coordinates are PDF points, radii must be positive (up to 14,400 points),
colors are 24-bit RGB. Filled shapes have a solid fill; outlines use a one-point
stroke. Invalid geometry or missing pages returns -3; opened/merged/split
read-only documents reject mutations with -7. Success returns 0.

For metadata, `set_subject`, `set_keywords`, `set_creator` and their matching
`subject`, `keywords`, `creator` getters use the existing checked Unicode
metadata storage, including non-Western text.

```mika
import { PdfDocument } from @pdf
func main() {
    doc = PdfDocument::create()
    page = doc.add_page(200,120)
    println(doc.ellipse(page,70,60,40,20,16711680,true))
    println(doc.circle(page,150,60,25,255,false))
    println(doc.set_subject("Curves"))
    println(doc.save("shapes.pdf"))
    _close = doc.close()
}
```

Expected output: four zero statuses and a real PDF containing eight cubic
curve operations. This is vector creation, not PDF rendering or a general
editor for imported documents. See [the test fixture](../../examples/native/image_pdf_advanced.mika).
