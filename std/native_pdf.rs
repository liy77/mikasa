//! Bounded native PDF document engine, shared by Astra and emitted Rust.
#![allow(dead_code)]
use lopdf::{
    content::{Content, Operation},
    dictionary, Document, Object, ObjectId, Stream, StringFormat,
};
use std::{
    collections::BTreeMap,
    io::{Cursor, Read, Write},
    path::Path,
    sync::{Mutex, OnceLock},
};
pub(crate) const INVALID: i64 = -3;
pub(crate) const BAD_HANDLE: i64 = -2;
pub(crate) const IO: i64 = -4;
pub(crate) const PDF: i64 = -5;
pub(crate) const LIMIT: i64 = -6;
pub(crate) const UNSUPPORTED: i64 = -7;
pub(crate) const CAPACITY: i64 = -9;
const MAX_FILE: usize = 16 * 1024 * 1024;
const MAX_STREAM: usize = 24 * 1024 * 1024;
const MAX_DOCS: usize = 16;
const MAX_PAGES: usize = 256;
const MAX_OBJECTS: usize = 8192;
const MAX_TEXT: usize = 256 * 1024;
struct PdfDoc {
    doc: Document,
    editable: bool,
}
#[derive(Default)]
pub(crate) struct Pdfs {
    docs: BTreeMap<i64, PdfDoc>,
    next: i64,
}
fn path_check(path: &Path) -> Result<(), i64> {
    let n = path.as_os_str().as_encoded_bytes().len();
    if n == 0 || n > 4096 {
        return Err(INVALID);
    }
    Ok(())
}
fn read(path: &Path) -> Result<Vec<u8>, i64> {
    path_check(path)?;
    let mut f = std::fs::File::open(path).map_err(|_| IO)?;
    if f.metadata().map_err(|_| IO)?.len() > MAX_FILE as u64 {
        return Err(LIMIT);
    }
    let mut bytes = Vec::new();
    Read::by_ref(&mut f)
        .take((MAX_FILE + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| IO)?;
    if bytes.len() > MAX_FILE {
        return Err(LIMIT);
    }
    Ok(bytes)
}
fn new_doc() -> (Document, ObjectId) {
    let mut doc = Document::with_version("1.7");
    let pages = doc.add_object(
        dictionary! { "Type" => "Pages", "Kids" => Object::Array(vec![]), "Count" => 0 },
    );
    let root = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    let info = doc.add_object(dictionary! { "Producer" => lopdf::text_string("Mikasa PDF") });
    doc.trailer.set("Root", root);
    doc.trailer.set("Info", info);
    (doc, pages)
}
fn root_pages(doc: &Document) -> Result<ObjectId, i64> {
    let root = doc
        .trailer
        .get(b"Root")
        .and_then(Object::as_reference)
        .map_err(|_| PDF)?;
    doc.get_dictionary(root)
        .and_then(|d| d.get(b"Pages"))
        .and_then(Object::as_reference)
        .map_err(|_| PDF)
}
fn page_id(doc: &Document, page: i64) -> Result<ObjectId, i64> {
    doc.get_pages()
        .get(&u32::try_from(page).map_err(|_| INVALID)?)
        .copied()
        .ok_or(INVALID)
}
fn memory(doc: &Document) -> usize {
    doc.objects
        .values()
        .map(|o| {
            if let Object::Stream(s) = o {
                s.content.len()
            } else {
                0
            }
        })
        .sum()
}
fn bounds(doc: &Document) -> Result<(), i64> {
    if doc.is_encrypted() {
        return Err(UNSUPPORTED);
    }
    if doc.objects.len() > MAX_OBJECTS
        || doc.max_id > 1_000_000
        || doc.get_pages().len() > MAX_PAGES
        || memory(doc) > MAX_STREAM
    {
        return Err(LIMIT);
    }
    root_pages(doc)?;
    Ok(())
}
fn point(n: i64) -> Result<Object, i64> {
    if !(-100000..=100000).contains(&n) {
        Err(INVALID)
    } else {
        Ok(n.into())
    }
}
fn positive(n: i64, max: i64) -> Result<Object, i64> {
    if !(1..=max).contains(&n) {
        Err(INVALID)
    } else {
        Ok(n.into())
    }
}
fn rgb(col: i64) -> Result<Vec<Object>, i64> {
    if !(0..=0xffffff).contains(&col) {
        return Err(INVALID);
    }
    Ok([16, 8, 0]
        .iter()
        .map(|shift| Object::Real(((col >> shift) & 255) as f32 / 255.0))
        .collect())
}
fn winansi(text: &str) -> Result<Vec<u8>, i64> {
    if text.len() > MAX_TEXT {
        return Err(LIMIT);
    }
    const SPECIAL: [char; 32] = [
        '€', '\0', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\0', 'Ž', '\0', '\0',
        '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\0', 'ž', 'Ÿ',
    ];
    text.chars()
        .map(|c| {
            let n = c as u32;
            if (32..=126).contains(&n) || (160..=255).contains(&n) {
                Ok(n as u8)
            } else if c != '\0' {
                SPECIAL
                    .iter()
                    .position(|x| *x == c)
                    .map(|i| 128 + i as u8)
                    .ok_or(UNSUPPORTED)
            } else {
                Err(INVALID)
            }
        })
        .collect()
}
fn append(doc: &mut Document, page: ObjectId, ops: Vec<Operation>) -> Result<i64, i64> {
    let mut all = Vec::with_capacity(ops.len() + 2);
    all.push(Operation::new("q", vec![]));
    all.extend(ops);
    all.push(Operation::new("Q", vec![]));
    let mut content = Content { operations: all }.encode().map_err(|_| PDF)?;
    // PDF /Contents arrays are concatenated. Separate tokens across streams.
    content.push(b'\n');
    if doc.objects.len() + 1 > MAX_OBJECTS || memory(doc) + content.len() > MAX_STREAM {
        return Err(LIMIT);
    }
    doc.add_page_contents(page, content).map_err(|_| PDF)?;
    Ok(0)
}
fn inherited(doc: &Document, id: ObjectId, key: &[u8]) -> Result<Option<Object>, i64> {
    let mut at = id;
    let mut seen = Vec::new();
    for _ in 0..64 {
        if seen.contains(&at) {
            return Err(PDF);
        }
        seen.push(at);
        let d = doc.get_dictionary(at).map_err(|_| PDF)?;
        if let Ok(v) = d.get(key) {
            return Ok(Some(v.clone()));
        }
        match d.get(b"Parent") {
            Ok(p) => at = p.as_reference().map_err(|_| PDF)?,
            Err(_) => return Ok(None),
        }
    }
    Err(LIMIT)
}
fn resolve<'a>(doc: &'a Document, obj: &'a Object) -> Result<&'a Object, i64> {
    if let Ok(id) = obj.as_reference() {
        doc.get_object(id).map_err(|_| PDF)
    } else {
        Ok(obj)
    }
}
fn page_extent(doc: &Document, page: i64, axis: usize) -> Result<i64, i64> {
    let id = page_id(doc, page)?;
    let obj = inherited(doc, id, b"MediaBox")?.ok_or(PDF)?;
    let arr = resolve(doc, &obj)?.as_array().map_err(|_| PDF)?;
    if arr.len() != 4 {
        return Err(PDF);
    }
    let a = arr[axis].as_float().map_err(|_| PDF)?;
    let b = arr[axis + 2].as_float().map_err(|_| PDF)?;
    let n = b - a;
    if !n.is_finite() || n <= 0.0 || n > 100000.0 {
        return Err(PDF);
    }
    Ok(n.round() as i64)
}
struct Bounded(Vec<u8>, bool);
impl Write for Bounded {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        if self.0.len() + b.len() > MAX_FILE {
            self.1 = true;
            return Err(std::io::Error::other("PDF output exceeds limit"));
        }
        self.0.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn info_key(k: i64) -> Result<&'static [u8], i64> {
    match k {
        0 => Ok(b"Title"),
        1 => Ok(b"Author"),
        2 => Ok(b"Subject"),
        3 => Ok(b"Keywords"),
        4 => Ok(b"Creator"),
        5 => Ok(b"Producer"),
        _ => Err(INVALID),
    }
}
impl Pdfs {
    fn get(&self, id: i64) -> Result<&PdfDoc, i64> {
        if id < 0 {
            return Err(id);
        }
        self.docs.get(&id).ok_or(BAD_HANDLE)
    }
    fn edit(&mut self, id: i64) -> Result<&mut Document, i64> {
        if id < 0 {
            return Err(id);
        }
        let d = self.docs.get_mut(&id).ok_or(BAD_HANDLE)?;
        if !d.editable {
            return Err(UNSUPPORTED);
        }
        Ok(&mut d.doc)
    }
    fn reserve(&self, n: usize) -> Result<(), i64> {
        if self
            .docs
            .values()
            .map(|d| memory(&d.doc))
            .sum::<usize>()
            .saturating_add(n)
            > MAX_STREAM
        {
            Err(LIMIT)
        } else {
            Ok(())
        }
    }
    fn put(&mut self, doc: Document, editable: bool) -> Result<i64, i64> {
        bounds(&doc)?;
        if self.docs.len() >= MAX_DOCS
            || self.docs.values().map(|d| memory(&d.doc)).sum::<usize>() + memory(&doc) > MAX_STREAM
        {
            return Err(LIMIT);
        }
        self.next = self.next.checked_add(1).ok_or(LIMIT)?;
        self.docs.insert(self.next, PdfDoc { doc, editable });
        Ok(self.next)
    }
    pub(crate) fn create(&mut self) -> Result<i64, i64> {
        self.put(new_doc().0, true)
    }
    pub(crate) fn open(&mut self, path: &Path) -> Result<i64, i64> {
        let bytes = read(path)?;
        if !bytes.starts_with(b"%PDF-") {
            return Err(PDF);
        }
        let d = Document::load_mem(&bytes).map_err(|_| PDF)?;
        self.put(d, false)
    }
    pub(crate) fn status(&self, id: i64) -> Result<i64, i64> {
        self.get(id).map(|_| 0)
    }
    pub(crate) fn close(&mut self, id: i64) -> Result<i64, i64> {
        if id < 0 {
            return Err(id);
        }
        self.docs.remove(&id).map(|_| 0).ok_or(BAD_HANDLE)
    }
    pub(crate) fn count(&self, id: i64) -> Result<i64, i64> {
        Ok(self.get(id)?.doc.get_pages().len() as i64)
    }
    pub(crate) fn extent(&self, id: i64, page: i64, axis: usize) -> Result<i64, i64> {
        page_extent(&self.get(id)?.doc, page, axis)
    }
    pub(crate) fn add_page(&mut self, id: i64, w: i64, h: i64) -> Result<i64, i64> {
        let media = vec![0.into(), 0.into(), positive(w, 14400)?, positive(h, 14400)?];
        let d = self.edit(id)?;
        let n = d.get_pages().len();
        if n >= MAX_PAGES || d.objects.len() + 3 > MAX_OBJECTS {
            return Err(LIMIT);
        }
        let root = root_pages(d)?;
        let font=d.add_object(dictionary!{"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica","Encoding"=>"WinAnsiEncoding"});
        let content = d.add_object(Stream::new(dictionary! {}, vec![]));
        let p=d.add_object(dictionary!{"Type"=>"Page","Parent"=>root,"MediaBox"=>Object::Array(media),"Contents"=>content,"Resources"=>dictionary!{"Font"=>dictionary!{"F1"=>font},"XObject"=>dictionary!{}}});
        let r = d.get_dictionary_mut(root).map_err(|_| PDF)?;
        r.get_mut(b"Kids")
            .and_then(Object::as_array_mut)
            .map_err(|_| PDF)?
            .push(p.into());
        r.set("Count", (n + 1) as i64);
        Ok((n + 1) as i64)
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn text(
        &mut self,
        id: i64,
        page: i64,
        x: i64,
        y: i64,
        size: i64,
        color: i64,
        text: &str,
    ) -> Result<i64, i64> {
        let bytes = winansi(text)?;
        self.reserve(bytes.len().saturating_mul(2).saturating_add(512))?;
        let ops = vec![
            Operation::new("rg", rgb(color)?),
            Operation::new("BT", vec![]),
            Operation::new(
                "Tf",
                vec![Object::Name(b"F1".to_vec()), positive(size, 512)?],
            ),
            Operation::new("Td", vec![point(x)?, point(y)?]),
            Operation::new("Tj", vec![Object::String(bytes, StringFormat::Hexadecimal)]),
            Operation::new("ET", vec![]),
        ];
        let d = self.edit(id)?;
        let p = page_id(d, page)?;
        append(d, p, ops)
    }
    pub(crate) fn line(&mut self, id: i64, page: i64, v: [i64; 6]) -> Result<i64, i64> {
        self.reserve(512)?;
        let [x1, y1, x2, y2, width, col] = v;
        let ops = vec![
            Operation::new("RG", rgb(col)?),
            Operation::new("w", vec![positive(width, 1000)?]),
            Operation::new("m", vec![point(x1)?, point(y1)?]),
            Operation::new("l", vec![point(x2)?, point(y2)?]),
            Operation::new("S", vec![]),
        ];
        let d = self.edit(id)?;
        let p = page_id(d, page)?;
        append(d, p, ops)
    }
    pub(crate) fn rect(&mut self, id: i64, page: i64, v: [i64; 6]) -> Result<i64, i64> {
        self.reserve(512)?;
        let [x, y, w, h, color, fill] = v;
        if !(0..=1).contains(&fill) {
            return Err(INVALID);
        }
        let ops = vec![
            Operation::new(if fill == 1 { "rg" } else { "RG" }, rgb(color)?),
            Operation::new(
                "re",
                vec![
                    point(x)?,
                    point(y)?,
                    positive(w, 14400)?,
                    positive(h, 14400)?,
                ],
            ),
            Operation::new(if fill == 1 { "f" } else { "S" }, vec![]),
        ];
        let d = self.edit(id)?;
        let p = page_id(d, page)?;
        append(d, p, ops)
    }
    pub(crate) fn ellipse(&mut self, id: i64, page: i64, v: [i64; 6]) -> Result<i64, i64> {
        let [cx, cy, rx, ry, color, fill] = v;
        point(cx)?;
        point(cy)?;
        positive(rx, 14400)?;
        positive(ry, 14400)?;
        if !(0..=1).contains(&fill) {
            return Err(INVALID);
        }
        let (cx, cy, rx, ry) = (cx as f32, cy as f32, rx as f32, ry as f32);
        let (kx, ky) = (rx * 0.552_284_8, ry * 0.552_284_8);
        let coords = |v: &[f32]| v.iter().copied().map(Object::Real).collect();
        let ops = vec![
            Operation::new(if fill == 1 { "rg" } else { "RG" }, rgb(color)?),
            Operation::new("w", vec![1.into()]),
            Operation::new("m", coords(&[cx + rx, cy])),
            Operation::new(
                "c",
                coords(&[cx + rx, cy + ky, cx + kx, cy + ry, cx, cy + ry]),
            ),
            Operation::new(
                "c",
                coords(&[cx - kx, cy + ry, cx - rx, cy + ky, cx - rx, cy]),
            ),
            Operation::new(
                "c",
                coords(&[cx - rx, cy - ky, cx - kx, cy - ry, cx, cy - ry]),
            ),
            Operation::new(
                "c",
                coords(&[cx + kx, cy - ry, cx + rx, cy - ky, cx + rx, cy]),
            ),
            Operation::new("h", vec![]),
            Operation::new(if fill == 1 { "f" } else { "S" }, vec![]),
        ];
        self.reserve(1024)?;
        let d = self.edit(id)?;
        let p = page_id(d, page)?;
        append(d, p, ops)
    }
    pub(crate) fn image(
        &mut self,
        id: i64,
        page: i64,
        v: [i64; 4],
        path: &Path,
    ) -> Result<i64, i64> {
        let [x, y, w, h] = v;
        let coords = vec![
            positive(w, 14400)?,
            0.into(),
            0.into(),
            positive(h, 14400)?,
            point(x)?,
            point(y)?,
        ];
        let bytes = read(path)?;
        let format = image::guess_format(&bytes).map_err(|_| PDF)?;
        if !matches!(format, image::ImageFormat::Png | image::ImageFormat::Jpeg) {
            return Err(UNSUPPORTED);
        }
        let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(2048);
        limits.max_image_height = Some(2048);
        limits.max_alloc = Some(32 * 1024 * 1024);
        reader.limits(limits);
        let im = reader.decode().map_err(|_| PDF)?.to_rgba8();
        let (iw, ih) = im.dimensions();
        if iw > 2048 || ih > 2048 || iw == 0 || ih == 0 {
            return Err(LIMIT);
        }
        let mut pixels = Vec::with_capacity(iw as usize * ih as usize * 3);
        for p in im.as_raw().as_chunks::<4>().0 {
            let a = p[3] as u32;
            for &c in &p[..3] {
                pixels.push(((c as u32 * a + 255 * (255 - a) + 127) / 255) as u8);
            }
        }
        let mut stream = Stream::new(
            dictionary! {"Type"=>"XObject","Subtype"=>"Image","Width"=>iw as i64,"Height"=>ih as i64,"ColorSpace"=>"DeviceRGB","BitsPerComponent"=>8},
            pixels,
        );
        stream.compress().map_err(|_| PDF)?;
        self.reserve(stream.content.len().saturating_add(256))?;
        let d = self.edit(id)?;
        let p = page_id(d, page)?;
        if d.objects.len() + 2 > MAX_OBJECTS || memory(d) + stream.content.len() + 256 > MAX_STREAM
        {
            return Err(LIMIT);
        }
        let name = format!("Im{}", d.max_id + 1);
        let img = d.add_object(stream);
        d.get_dictionary_mut(p)
            .and_then(|d| d.get_mut(b"Resources"))
            .and_then(Object::as_dict_mut)
            .and_then(|d| d.get_mut(b"XObject"))
            .and_then(Object::as_dict_mut)
            .map_err(|_| PDF)?
            .set(name.as_bytes(), img);
        append(
            d,
            p,
            vec![
                Operation::new("cm", coords),
                Operation::new("Do", vec![Object::Name(name.into_bytes())]),
            ],
        )
    }
    pub(crate) fn save(&self, id: i64, path: &Path) -> Result<i64, i64> {
        let mut d = self.get(id)?.doc.clone();
        if d.get_pages().is_empty() {
            return Err(INVALID);
        }
        path_check(path)?;
        let mut out = Bounded(Vec::new(), false);
        if d.save_to(&mut out).is_err() {
            return Err(if out.1 { LIMIT } else { PDF });
        }
        std::fs::write(path, out.0).map_err(|_| IO)?;
        Ok(0)
    }
    pub(crate) fn set_info(&mut self, id: i64, key: i64, value: &str) -> Result<i64, i64> {
        let key = info_key(key)?;
        if value.len() > 4096 {
            return Err(LIMIT);
        }
        let d = self.edit(id)?;
        let info = d
            .trailer
            .get(b"Info")
            .and_then(Object::as_reference)
            .map_err(|_| PDF)?;
        d.get_dictionary_mut(info)
            .map_err(|_| PDF)?
            .set(key, lopdf::text_string(value));
        Ok(0)
    }
    pub(crate) fn info(&self, id: i64, key: i64) -> Result<String, i64> {
        let key = info_key(key)?;
        let d = &self.get(id)?.doc;
        let info = d.trailer.get(b"Info").map_err(|_| PDF)?;
        let obj = resolve(d, info)?
            .as_dict()
            .map_err(|_| PDF)?
            .get(key)
            .map_err(|_| PDF)?;
        let text = lopdf::decode_text_string(resolve(d, obj)?).map_err(|_| PDF)?;
        if text.len() > MAX_TEXT {
            return Err(LIMIT);
        }
        Ok(text)
    }
    pub(crate) fn extract(&self, id: i64, page: i64) -> Result<String, i64> {
        let d = &self.get(id)?.doc;
        page_id(d, page)?;
        let s = d.extract_text(&[page as u32]).map_err(|_| PDF)?;
        if s.len() > MAX_TEXT {
            return Err(LIMIT);
        }
        Ok(s)
    }
    pub(crate) fn subset(&mut self, id: i64, first: i64, last: i64) -> Result<i64, i64> {
        let d = &self.get(id)?.doc;
        let pages = d.get_pages();
        if first < 1 || last < first || last > pages.len() as i64 {
            return Err(INVALID);
        }
        let mut out = new_doc();
        copy_pages(d, &mut out, first, last)?;
        out.0.prune_objects();
        self.put(out.0, false)
    }
    pub(crate) fn merge(&mut self, left: i64, right: i64) -> Result<i64, i64> {
        let a = &self.get(left)?.doc;
        let b = &self.get(right)?.doc;
        let n = a.get_pages().len();
        let m = b.get_pages().len();
        if n + m > MAX_PAGES || n == 0 || m == 0 || memory(a) + memory(b) > MAX_STREAM {
            return Err(LIMIT);
        }
        let mut out = new_doc();
        copy_pages(a, &mut out, 1, n as i64)?;
        copy_pages(b, &mut out, 1, m as i64)?;
        out.0.prune_objects();
        self.put(out.0, false)
    }
}
// Flatten only plain page trees. Page-level annotations/structure and forms are not silently dropped.
fn copy_pages(
    src: &Document,
    out: &mut (Document, ObjectId),
    first: i64,
    last: i64,
) -> Result<(), i64> {
    let mut src = src.clone();
    let cat = src
        .trailer
        .get(b"Root")
        .and_then(Object::as_reference)
        .and_then(|id| src.get_dictionary(id))
        .map_err(|_| PDF)?;
    if [b"AcroForm".as_slice(), b"StructTreeRoot", b"OCProperties"]
        .iter()
        .any(|k| cat.get(k).is_ok())
    {
        return Err(UNSUPPORTED);
    }
    src.renumber_objects_with(out.0.max_id.checked_add(1).ok_or(LIMIT)?);
    let pages = src.get_pages();
    let mut kids = Vec::new();
    for i in first..=last {
        let id = *pages.get(&(i as u32)).ok_or(INVALID)?;
        let mut page = src.get_dictionary(id).map_err(|_| PDF)?.clone();
        if page.get(b"Annots").is_ok()
            || page.get(b"StructParents").is_ok()
            || page.get(b"AA").is_ok()
        {
            return Err(UNSUPPORTED);
        }
        for key in [b"MediaBox".as_slice(), b"CropBox", b"Resources", b"Rotate"] {
            if let Some(v) = inherited(&src, id, key)? {
                page.set(key, v);
            }
        }
        if page.get(b"MediaBox").is_err() {
            return Err(PDF);
        }
        page.set("Parent", out.1);
        src.objects.insert(id, Object::Dictionary(page));
        kids.push(Object::Reference(id));
    }
    out.0.max_id = src.max_id;
    out.0.objects.extend(src.objects);
    let root = out.0.get_dictionary_mut(out.1).map_err(|_| PDF)?;
    let existing = root
        .get_mut(b"Kids")
        .and_then(Object::as_array_mut)
        .map_err(|_| PDF)?;
    existing.extend(kids);
    let n = existing.len();
    root.set("Count", n as i64);
    Ok(())
}
fn state() -> &'static Mutex<Pdfs> {
    static STATE: OnceLock<Mutex<Pdfs>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(Pdfs::default()))
}
fn access(f: impl FnOnce(&mut Pdfs) -> Result<i64, i64>) -> i64 {
    match state().lock() {
        Ok(mut s) => f(&mut s).unwrap_or_else(|e| e),
        Err(_) => IO,
    }
}
fn text_access(f: impl FnOnce(&mut Pdfs) -> Result<String, i64>) -> String {
    state()
        .lock()
        .ok()
        .and_then(|mut s| f(&mut s).ok())
        .unwrap_or_default()
}
#[derive(Debug, Clone, Copy)]
pub struct PdfDocument {
    handle: i64,
}
#[allow(non_snake_case, clippy::too_many_arguments)]
impl PdfDocument {
    fn token(handle: i64) -> Self {
        Self { handle }
    }
    pub fn create() -> Self {
        Self::token(access(|s| s.create()))
    }
    pub fn open(path: impl AsRef<Path>) -> Self {
        Self::token(access(|s| s.open(path.as_ref())))
    }
    pub fn status(&self) -> i64 {
        access(|s| s.status(self.handle))
    }
    pub fn valid(&self) -> bool {
        self.status() == 0
    }
    pub fn close(&self) -> i64 {
        access(|s| s.close(self.handle))
    }
    pub fn page_count(&self) -> i64 {
        access(|s| s.count(self.handle))
    }
    pub fn add_page(&self, width: i64, height: i64) -> i64 {
        access(|s| s.add_page(self.handle, width, height))
    }
    pub fn page_width(&self, page: i64) -> i64 {
        access(|s| s.extent(self.handle, page, 0))
    }
    pub fn page_height(&self, page: i64) -> i64 {
        access(|s| s.extent(self.handle, page, 1))
    }
    pub fn text(&self, page: i64, x: i64, y: i64, size: i64, value: impl AsRef<str>) -> i64 {
        self.text_color(page, x, y, size, 0, value)
    }
    pub fn text_color(
        &self,
        page: i64,
        x: i64,
        y: i64,
        size: i64,
        color: i64,
        value: impl AsRef<str>,
    ) -> i64 {
        access(|s| s.text(self.handle, page, x, y, size, color, value.as_ref()))
    }
    pub fn line(
        &self,
        page: i64,
        x1: i64,
        y1: i64,
        x2: i64,
        y2: i64,
        width: i64,
        color: i64,
    ) -> i64 {
        access(|s| s.line(self.handle, page, [x1, y1, x2, y2, width, color]))
    }
    pub fn rect(
        &self,
        page: i64,
        x: i64,
        y: i64,
        width: i64,
        height: i64,
        color: i64,
        fill: bool,
    ) -> i64 {
        access(|s| {
            s.rect(
                self.handle,
                page,
                [x, y, width, height, color, i64::from(fill)],
            )
        })
    }
    pub fn ellipse(
        &self,
        page: i64,
        cx: i64,
        cy: i64,
        rx: i64,
        ry: i64,
        color: i64,
        fill: bool,
    ) -> i64 {
        access(|s| s.ellipse(self.handle, page, [cx, cy, rx, ry, color, i64::from(fill)]))
    }
    pub fn circle(&self, page: i64, cx: i64, cy: i64, radius: i64, color: i64, fill: bool) -> i64 {
        self.ellipse(page, cx, cy, radius, radius, color, fill)
    }
    pub fn image(
        &self,
        page: i64,
        x: i64,
        y: i64,
        width: i64,
        height: i64,
        path: impl AsRef<Path>,
    ) -> i64 {
        access(|s| s.image(self.handle, page, [x, y, width, height], path.as_ref()))
    }
    pub fn save(&self, path: impl AsRef<Path>) -> i64 {
        access(|s| s.save(self.handle, path.as_ref()))
    }
    pub fn set_metadata(&self, key: i64, value: impl AsRef<str>) -> i64 {
        access(|s| s.set_info(self.handle, key, value.as_ref()))
    }
    pub fn set_title(&self, value: impl AsRef<str>) -> i64 {
        self.set_metadata(0, value)
    }
    pub fn set_author(&self, value: impl AsRef<str>) -> i64 {
        self.set_metadata(1, value)
    }
    pub fn set_subject(&self, value: impl AsRef<str>) -> i64 {
        self.set_metadata(2, value)
    }
    pub fn set_keywords(&self, value: impl AsRef<str>) -> i64 {
        self.set_metadata(3, value)
    }
    pub fn set_creator(&self, value: impl AsRef<str>) -> i64 {
        self.set_metadata(4, value)
    }
    pub fn subject(&self) -> String {
        self.metadata(2)
    }
    pub fn keywords(&self) -> String {
        self.metadata(3)
    }
    pub fn creator(&self) -> String {
        self.metadata(4)
    }
    pub fn metadata_length(&self, key: i64) -> i64 {
        access(|s| s.info(self.handle, key).map(|v| v.len() as i64))
    }
    pub fn metadata(&self, key: i64) -> String {
        text_access(|s| s.info(self.handle, key))
    }
    pub fn title(&self) -> String {
        self.metadata(0)
    }
    pub fn author(&self) -> String {
        self.metadata(1)
    }
    pub fn text_length(&self, page: i64) -> i64 {
        access(|s| s.extract(self.handle, page).map(|v| v.len() as i64))
    }
    pub fn extract_text(&self, page: i64) -> String {
        text_access(|s| s.extract(self.handle, page))
    }
    pub fn split(&self, first: i64, last: i64) -> Self {
        Self::token(access(|s| s.subset(self.handle, first, last)))
    }
    pub fn merge(&self, other: Self) -> Self {
        Self::token(access(|s| s.merge(self.handle, other.handle)))
    }
}
