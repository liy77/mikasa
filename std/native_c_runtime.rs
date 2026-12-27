// Trusted scalar C ABI registry shared by Astra and the generated Rust backend.
// This is the ONLY module that loads library code or calls a foreign pointer.
// The caller must know and declare the actual C signature; the OS cannot
// validate it. Never expose pointers, varargs, callbacks, or a general ABI.
use libloading::Library;
use std::{collections::BTreeMap, path::Path};

const C_MAX_LIBS: usize = 32;
const C_MAX_FUNCTIONS: usize = 256;
const C_MAX_PATH: usize = 4096;
const C_MAX_NAME: usize = 255;

#[derive(Clone, Copy)]
enum CPointer {
    Void0(unsafe extern "C" fn()),
    VoidI32(unsafe extern "C" fn(i32)),
    F64I32(unsafe extern "C" fn(f64, i32) -> f64),
    I32F64(unsafe extern "C" fn(i32, f64) -> f64),
    I32N0(unsafe extern "C" fn() -> i32),
    I32N1(unsafe extern "C" fn(i32) -> i32),
    I32N2(unsafe extern "C" fn(i32, i32) -> i32),
    I32N3(unsafe extern "C" fn(i32, i32, i32) -> i32),
    I64N0(unsafe extern "C" fn() -> i64),
    I64N1(unsafe extern "C" fn(i64) -> i64),
    I64N2(unsafe extern "C" fn(i64, i64) -> i64),
    I64N3(unsafe extern "C" fn(i64, i64, i64) -> i64),
    F32N0(unsafe extern "C" fn() -> f32),
    F32N1(unsafe extern "C" fn(f32) -> f32),
    F32N2(unsafe extern "C" fn(f32, f32) -> f32),
    F32N3(unsafe extern "C" fn(f32, f32, f32) -> f32),
    F64N0(unsafe extern "C" fn() -> f64),
    F64N1(unsafe extern "C" fn(f64) -> f64),
    F64N2(unsafe extern "C" fn(f64, f64) -> f64),
    F64N3(unsafe extern "C" fn(f64, f64, f64) -> f64),
}
impl CPointer {
    fn resolve(lib: &Library, symbol: &[u8], signature: i64) -> Result<Self, String> {
        // SAFETY: The only supported function types are listed here. The
        // caller explicitly declares the real signature and trusts the
        // library; lookup alone cannot prove it. The copied function pointer
        // remains private and its library remains live for every call.
        unsafe {
            macro_rules! load {
                ($variant:ident, $ty:ty) => {{
                    let pointer = lib
                        .get::<$ty>(symbol)
                        .map_err(|err| format!("C: symbol lookup failed: {err}"))?;
                    Ok(Self::$variant(*pointer))
                }};
            }
            match signature {
                0 => load!(I32N0, unsafe extern "C" fn() -> i32),
                1 => load!(I32N1, unsafe extern "C" fn(i32) -> i32),
                2 => load!(I32N2, unsafe extern "C" fn(i32, i32) -> i32),
                3 => load!(I32N3, unsafe extern "C" fn(i32, i32, i32) -> i32),
                4 => load!(I64N0, unsafe extern "C" fn() -> i64),
                5 => load!(I64N1, unsafe extern "C" fn(i64) -> i64),
                6 => load!(I64N2, unsafe extern "C" fn(i64, i64) -> i64),
                7 => load!(I64N3, unsafe extern "C" fn(i64, i64, i64) -> i64),
                8 => load!(F32N0, unsafe extern "C" fn() -> f32),
                9 => load!(F32N1, unsafe extern "C" fn(f32) -> f32),
                10 => load!(F32N2, unsafe extern "C" fn(f32, f32) -> f32),
                11 => load!(F32N3, unsafe extern "C" fn(f32, f32, f32) -> f32),
                12 => load!(F64N0, unsafe extern "C" fn() -> f64),
                13 => load!(F64N1, unsafe extern "C" fn(f64) -> f64),
                14 => load!(F64N2, unsafe extern "C" fn(f64, f64) -> f64),
                15 => load!(F64N3, unsafe extern "C" fn(f64, f64, f64) -> f64),
                32 => load!(Void0, unsafe extern "C" fn()),
                33 => load!(VoidI32, unsafe extern "C" fn(i32)),
                34 => load!(F64I32, unsafe extern "C" fn(f64, i32) -> f64),
                35 => load!(I32F64, unsafe extern "C" fn(i32, f64) -> f64),
                _ => Err("C: unsupported declared signature".into()),
            }
        }
    }

    fn invoke(self, signature: i64, args: [i64; 3]) -> Result<i64, String> {
        // SAFETY: The caller's declared ABI was used to resolve the function
        // pointer. Match the exact lane and arity again and validate narrowing.
        // The registry keeps the library live until this synchronous call ends.
        unsafe {
            let int32 = |value| i32::try_from(value).map_err(|_| "C: i32 argument out of range");
            let float32 = |value| {
                u32::try_from(value)
                    .map(f32::from_bits)
                    .map_err(|_| "C: invalid f32 bit representation")
            };
            match (self, signature) {
                (Self::I32N0(p), 0) => Ok(i64::from(p())),
                (Self::I32N1(p), 1) => Ok(i64::from(p(int32(args[0])?))),
                (Self::I32N2(p), 2) => Ok(i64::from(p(int32(args[0])?, int32(args[1])?))),
                (Self::I32N3(p), 3) => Ok(i64::from(p(
                    int32(args[0])?,
                    int32(args[1])?,
                    int32(args[2])?,
                ))),
                (Self::I64N0(p), 4) => Ok(p()),
                (Self::I64N1(p), 5) => Ok(p(args[0])),
                (Self::I64N2(p), 6) => Ok(p(args[0], args[1])),
                (Self::I64N3(p), 7) => Ok(p(args[0], args[1], args[2])),
                (Self::F32N0(p), 8) => Ok(i64::from(p().to_bits())),
                (Self::F32N1(p), 9) => Ok(i64::from(p(float32(args[0])?).to_bits())),
                (Self::F32N2(p), 10) => {
                    Ok(i64::from(p(float32(args[0])?, float32(args[1])?).to_bits()))
                }
                (Self::F32N3(p), 11) => Ok(i64::from(
                    p(float32(args[0])?, float32(args[1])?, float32(args[2])?).to_bits(),
                )),
                (Self::F64N0(p), 12) => Ok(p().to_bits() as i64),
                (Self::F64N1(p), 13) => Ok(p(f64::from_bits(args[0] as u64)).to_bits() as i64),
                (Self::F64N2(p), 14) => Ok(p(
                    f64::from_bits(args[0] as u64),
                    f64::from_bits(args[1] as u64),
                )
                .to_bits() as i64),
                (Self::F64N3(p), 15) => Ok(p(
                    f64::from_bits(args[0] as u64),
                    f64::from_bits(args[1] as u64),
                    f64::from_bits(args[2] as u64),
                )
                .to_bits() as i64),
                (Self::Void0(p), 32) => {
                    p();
                    Ok(0)
                }
                (Self::VoidI32(p), 33) => {
                    p(int32(args[0])?);
                    Ok(0)
                }
                (Self::F64I32(p), 34) => {
                    Ok(p(f64::from_bits(args[0] as u64), int32(args[1])?).to_bits() as i64)
                }
                (Self::I32F64(p), 35) => {
                    Ok(p(int32(args[0])?, f64::from_bits(args[1] as u64)).to_bits() as i64)
                }
                _ => Err("C: call does not match declared lane and arity".into()),
            }
        }
    }
}

struct CBinding {
    library: i64,
    pointer: CPointer,
}

#[derive(Default)]
pub(crate) struct CRegistry {
    next: i64,
    libraries: BTreeMap<i64, Library>,
    functions: BTreeMap<i64, CBinding>,
    linked_paths: BTreeMap<String, i64>,
    verified_paths: BTreeMap<String, i64>,
    linked_functions: BTreeMap<(i64, String), (i64, i64)>,
}

impl CRegistry {
    fn next_id(&self) -> Result<i64, String> {
        self.next
            .checked_add(1)
            .ok_or_else(|| "C: handle space exhausted".into())
    }

    pub(crate) fn open_trusted(&mut self, path: &str) -> Result<i64, String> {
        if path.is_empty() || path.len() > C_MAX_PATH || path.contains('\0') {
            return Err("C: invalid library path".into());
        }
        let path = Path::new(path);
        if !path.is_absolute() {
            return Err("C: an explicit absolute trusted library path is required".into());
        }
        let path = path
            .canonicalize()
            .map_err(|err| format!("C: library path unavailable: {err}"))?;
        if !path.is_file() {
            return Err("C: library path is not a regular file".into());
        }
        if self.libraries.len() >= C_MAX_LIBS {
            return Err("C: too many live libraries".into());
        }
        let id = self.next_id()?;
        // SAFETY: This operation explicitly requires a trusted native library.
        // Loading may execute native constructors and resolve dependencies.
        // Never perform it on untrusted source or a guessed/default path.
        let library =
            unsafe { Library::new(&path) }.map_err(|err| format!("C: load failed: {err}"))?;
        self.libraries.insert(id, library);
        self.next = id;
        Ok(id)
    }

    // Dynamic declarations retain a library reference for the registry's
    // lifetime, allowing C globals to survive repeated calls.
    pub(crate) fn open_linked(&mut self, path: &str) -> Result<i64, String> {
        if let Some(&id) = self.linked_paths.get(path) {
            return Ok(id);
        }
        let id = self.open_trusted(path)?;
        self.linked_paths.insert(path.to_owned(), id);
        Ok(id)
    }

    // Cargo adapters are trusted native libraries, but the content-addressed
    // filename must still match the actual bytes before the first load.
    // Cache verified handles separately so an ordinary open_linked call cannot
    // bypass this check. Not a sandbox against concurrent native file mutation.
    pub(crate) fn open_verified_linked(&mut self, path: &str) -> Result<i64, String> {
        use sha2::{Digest, Sha256};
        use std::io::Read;
        if let Some(&id) = self.verified_paths.get(path) {
            return Ok(id);
        }
        let file = Path::new(path);
        if !file.is_absolute() {
            return Err("C: adapter requires an absolute path".into());
        }
        let digest = file
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix(&format!("{}adapter-", std::env::consts::DLL_PREFIX)))
            .and_then(|s| s.strip_suffix(std::env::consts::DLL_SUFFIX))
            .filter(|s| {
                s.len() == 64
                    && s.bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
            .ok_or("C: invalid Cargo adapter digest filename")?;
        let file = file
            .canonicalize()
            .map_err(|e| format!("C: adapter path unavailable: {e}"))?;
        let meta = std::fs::metadata(&file).map_err(|e| format!("C: adapter metadata: {e}"))?;
        if !meta.is_file() || meta.len() > 256 * 1024 * 1024 {
            return Err("C: adapter must be a bounded regular file".into());
        }
        let mut reader = std::fs::File::open(&file)
            .map_err(|e| format!("C: adapter read: {e}"))?
            .take(256 * 1024 * 1024 + 1);
        let mut hash = Sha256::new();
        let count =
            std::io::copy(&mut reader, &mut hash).map_err(|e| format!("C: adapter hash: {e}"))?;
        if count > 256 * 1024 * 1024 || format!("{:x}", hash.finalize()) != digest {
            return Err("C: Cargo adapter digest mismatch".into());
        }
        let id = self.open_trusted(file.to_str().ok_or("C: adapter path is not UTF-8")?)?;
        self.verified_paths.insert(path.to_owned(), id);
        Ok(id)
    }

    pub(crate) fn bind(
        &mut self,
        library: i64,
        symbol: &str,
        signature: i64,
    ) -> Result<i64, String> {
        if !(0..16).contains(&signature) && !(32..36).contains(&signature) {
            return Err("C: unsupported declared signature".into());
        }
        // ASCII C export names only; no ordinal, pointer, or embedded NUL.
        if symbol.is_empty()
            || symbol.len() > C_MAX_NAME
            || !symbol
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
            || symbol.as_bytes()[0].is_ascii_digit()
        {
            return Err("C: invalid C export name".into());
        }
        if self.functions.len() >= C_MAX_FUNCTIONS {
            return Err("C: too many live bindings".into());
        }
        let id = self.next_id()?;
        let lib = self
            .libraries
            .get(&library)
            .ok_or("C: invalid or closed library handle")?;
        let pointer = CPointer::resolve(lib, symbol.as_bytes(), signature)?;
        self.functions.insert(id, CBinding { library, pointer });
        self.next = id;
        Ok(id)
    }

    pub(crate) fn bind_linked(
        &mut self,
        library: i64,
        symbol: &str,
        signature: i64,
    ) -> Result<i64, String> {
        let key = (library, symbol.to_owned());
        if let Some(&(prior, function)) = self.linked_functions.get(&key) {
            if prior != signature {
                return Err("C: conflicting declarations for a linked symbol".into());
            }
            return Ok(function);
        }
        let function = self.bind(library, symbol, signature)?;
        self.linked_functions.insert(key, (signature, function));
        Ok(function)
    }

    pub(crate) fn call(
        &self,
        function: i64,
        signature: i64,
        args: [i64; 3],
    ) -> Result<i64, String> {
        let binding = self
            .functions
            .get(&function)
            .ok_or("C: invalid or closed function handle")?;
        if !self.libraries.contains_key(&binding.library) {
            return Err("C: invalid or closed library handle".into());
        }
        binding.pointer.invoke(signature, args)
    }

    pub(crate) fn close_library(&mut self, library: i64) -> Result<(), String> {
        if !self.libraries.contains_key(&library) {
            return Err("C: invalid or closed library handle".into());
        }
        // Forget the pointers before unloading the library.
        self.functions
            .retain(|_, binding| binding.library != library);
        self.linked_functions.retain(|(id, _), _| *id != library);
        self.linked_paths.retain(|_, id| *id != library);
        self.verified_paths.retain(|_, id| *id != library);
        self.libraries.remove(&library);
        Ok(())
    }

    pub(crate) fn close_function(&mut self, function: i64) -> Result<(), String> {
        self.functions
            .remove(&function)
            .ok_or_else(|| "C: invalid or closed function handle".to_owned())?;
        self.linked_functions.retain(|_, (_, id)| *id != function);
        Ok(())
    }
}
