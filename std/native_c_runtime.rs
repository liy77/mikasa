// Trusted scalar C ABI registry shared by Astra and the generated Rust backend.
// This is the ONLY module that loads library code or calls a foreign pointer.
// The caller must know and declare the actual C signature; the OS cannot
// validate it. Addresses reach Mikasa as int values. Memory allocated here is
// bounds checked; any other address needs an explicit trusted access.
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
    extra: CExtra,
}

/// A Rust import bridge built in the compiler's cache, or its copy beside the executable.
fn resolve_trusted_library(path: &Path) -> Result<std::path::PathBuf, String> {
    if path.is_file() {
        return path
            .canonicalize()
            .map_err(|err| format!("C: library path unavailable: {err}"));
    }
    let lossy = path.to_string_lossy();
    if lossy.contains("mikasa-interop") {
        if let Some(name) = path.file_name() {
            if let Some(beside) = std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(|dir| dir.join(name)))
            {
                if beside.is_file() {
                    return beside
                        .canonicalize()
                        .map_err(|err| format!("C: library path unavailable: {err}"));
                }
            }
        }
    }
    path.canonicalize()
        .map_err(|err| format!("C: library path unavailable: {err}"))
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
        let path = resolve_trusted_library(path)?;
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
        c_export_name(symbol)?;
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
        self.extra.functions.retain(|_, f| f.library != library);
        self.extra.linked.retain(|(id, _), _| *id != library);
        self.extra.systems.retain(|_, id| *id != library);
        self.libraries.remove(&library);
        Ok(())
    }

    pub(crate) fn close_function(&mut self, function: i64) -> Result<(), String> {
        if self.extra.functions.remove(&function).is_some() {
            self.extra.linked.retain(|_, (_, id)| *id != function);
            return Ok(());
        }
        self.functions
            .remove(&function)
            .ok_or_else(|| "C: invalid or closed function handle".to_owned())?;
        self.linked_functions.retain(|_, (_, id)| *id != function);
        Ok(())
    }
}

// ---------------------------------------------------------------- general ABI

const C_MAX_ARGS: usize = 16;
const C_MAX_BLOCKS: usize = 65536;
const C_MAX_BLOCK: i64 = 1 << 30;
const C_CALLBACKS: usize = 32;
const C_CALLBACK_EVENTS: usize = 65536;

/// One C value: how wide it is, and whether it travels in a float register.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CLane {
    Void,
    Bool,
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    I64,
    U64,
    F32,
    F64,
    Ptr,
}
impl CLane {
    fn parse(name: &str) -> Result<Self, String> {
        use std::ffi::{c_char, c_long};
        Ok(match name {
            "void" => Self::Void,
            "bool" => Self::Bool,
            "i8" | "schar" => Self::I8,
            "u8" | "uchar" => Self::U8,
            // Whether char has a sign, and how wide long is, depend on this host.
            "char" if c_char::MIN == 0 => Self::U8,
            "char" => Self::I8,
            "i16" => Self::I16,
            "u16" => Self::U16,
            "i32" => Self::I32,
            "u32" => Self::U32,
            "long" if size_of::<c_long>() == 4 => Self::I32,
            "ulong" if size_of::<c_long>() == 4 => Self::U32,
            "i64" | "long" => Self::I64,
            "u64" | "ulong" => Self::U64,
            "isize" if size_of::<usize>() == 4 => Self::I32,
            "usize" if size_of::<usize>() == 4 => Self::U32,
            "isize" => Self::I64,
            "usize" => Self::U64,
            "f32" => Self::F32,
            "f64" => Self::F64,
            "ptr" => Self::Ptr,
            _ => return Err(format!("C: unknown type {name:?} in a declared signature")),
        })
    }
    fn float(self) -> bool {
        matches!(self, Self::F32 | Self::F64)
    }
    fn size(self) -> usize {
        match self {
            Self::Void => 0,
            Self::Bool | Self::I8 | Self::U8 => 1,
            Self::I16 | Self::U16 => 2,
            Self::I32 | Self::U32 | Self::F32 => 4,
            Self::I64 | Self::U64 | Self::F64 => 8,
            Self::Ptr => size_of::<usize>(),
        }
    }
    /// Checks a Mikasa value against the C type and gives the register bits.
    /// u64 and pointers keep all 64 bits of the Mikasa int.
    fn encode(self, v: i64) -> Result<i64, String> {
        let fits = match self {
            Self::Void => false,
            Self::Bool => matches!(v, 0 | 1),
            Self::I8 => i8::try_from(v).is_ok(),
            Self::U8 => u8::try_from(v).is_ok(),
            Self::I16 => i16::try_from(v).is_ok(),
            Self::U16 => u16::try_from(v).is_ok(),
            Self::I32 => i32::try_from(v).is_ok(),
            Self::U32 | Self::F32 => u32::try_from(v).is_ok(),
            Self::Ptr => size_of::<usize>() == 8 || u32::try_from(v).is_ok(),
            Self::I64 | Self::U64 | Self::F64 => true,
        };
        if fits {
            Ok(v)
        } else {
            Err(format!("C: {v} is out of range for {self:?}"))
        }
    }
    /// The Mikasa value of a result register: the bits above the C type are undefined.
    fn decode(self, v: i64) -> i64 {
        match self {
            Self::Void => 0,
            Self::Bool => i64::from(v as u8 != 0),
            Self::I8 => i64::from(v as i8),
            Self::U8 => i64::from(v as u8),
            Self::I16 => i64::from(v as i16),
            Self::U16 => i64::from(v as u16),
            Self::I32 => i64::from(v as i32),
            Self::U32 | Self::F32 => i64::from(v as u32),
            Self::Ptr => v as usize as i64,
            Self::I64 | Self::U64 | Self::F64 => v,
        }
    }
}

/// `i32(ptr,u32,f64)`: the result, then the arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CSignature {
    result: CLane,
    args: Vec<CLane>,
}
impl CSignature {
    fn parse(text: &str) -> Result<Self, String> {
        let (result, rest) = text
            .split_once('(')
            .ok_or("C: a signature looks like i32(ptr,u32)")?;
        let list = rest
            .strip_suffix(')')
            .ok_or("C: a signature looks like i32(ptr,u32)")?;
        let args = if list.trim().is_empty() {
            Vec::new()
        } else {
            list.split(',')
                .map(|t| CLane::parse(t.trim()))
                .collect::<Result<Vec<_>, _>>()?
        };
        if args.len() > C_MAX_ARGS {
            return Err(format!("C: at most {C_MAX_ARGS} arguments"));
        }
        if args.contains(&CLane::Void) {
            return Err("C: void is only a result type".into());
        }
        Ok(Self {
            result: CLane::parse(result.trim())?,
            args,
        })
    }
    /// # Safety
    /// `at` must be a function with exactly this C signature, and the pointers
    /// among `values` must be what it expects.
    unsafe fn call(&self, at: usize, values: &[i64]) -> Result<i64, String> {
        if values.len() != self.args.len() {
            return Err(format!(
                "C: this function takes {} arguments, not {}",
                self.args.len(),
                values.len()
            ));
        }
        let mut bits = Vec::with_capacity(values.len());
        for (lane, value) in self.args.iter().zip(values) {
            bits.push((lane.encode(*value)?, lane.float()));
        }
        #[cfg(all(target_vendor = "apple", target_arch = "aarch64"))]
        {
            // Apple packs small stack arguments, so only full words can go there.
            let (mut ints, mut floats) = (0, 0);
            for lane in &self.args {
                let used = if lane.float() { &mut floats } else { &mut ints };
                *used += 1;
                if *used > 8 && lane.size() < 8 {
                    return Err("C: this host needs 8-byte types after the eighth argument".into());
                }
            }
        }
        #[cfg(all(windows, target_arch = "x86_64"))]
        let raw = unsafe { c_call_win64(at, &bits, self.result) };
        #[cfg(all(not(windows), any(target_arch = "x86_64", target_arch = "aarch64")))]
        let raw = unsafe { c_call_registers(at, &bits, self.result) };
        #[cfg(all(windows, target_arch = "aarch64"))]
        let raw = unsafe { c_call_registers(at, &bits, self.result) };
        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
        let raw: i64 = {
            let _ = (at, bits);
            return Err("C: general signatures need x86-64 or ARM64".into());
        };
        Ok(self.result.decode(raw))
    }
}

/// System V x86-64 and AAPCS64: integers and floats fill their own registers in order, and what
/// does not fit goes to the stack in 8-byte slots. The caller removes the stack arguments, so
/// slots the function does not know about are harmless.
#[cfg(any(all(not(windows), target_arch = "x86_64"), target_arch = "aarch64"))]
unsafe fn c_call_registers(at: usize, args: &[(i64, bool)], result: CLane) -> i64 {
    const INTS: usize = if cfg!(target_arch = "aarch64") { 8 } else { 6 };
    let (mut g, mut f, mut stack) = ([0i64; INTS], [0f64; 8], [0i64; C_MAX_ARGS]);
    let (mut gn, mut fnn, mut sn) = (0, 0, 0);
    for &(value, float) in args {
        if float && fnn < 8 {
            f[fnn] = f64::from_bits(value as u64);
            fnn += 1;
        } else if !float && gn < INTS {
            g[gn] = value;
            gn += 1;
        } else {
            stack[sn] = value;
            sn += 1;
        }
    }
    let s = stack;
    macro_rules! call {
        ($ret:ty; $($i:literal)*) => {{
            type F = unsafe extern "C" fn($(c_call_registers_word!($i),)* f64, f64, f64, f64, f64, f64, f64, f64,
                i64, i64, i64, i64, i64, i64, i64, i64, i64, i64) -> $ret;
            let p: F = unsafe { std::mem::transmute(at) };
            unsafe { p($(g[$i],)* f[0], f[1], f[2], f[3], f[4], f[5], f[6], f[7],
                s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7], s[8], s[9]) }
        }};
    }
    macro_rules! c_call_registers_word {
        ($i:literal) => {
            i64
        };
    }
    #[cfg(target_arch = "aarch64")]
    macro_rules! typed {
        ($ret:ty) => { call!($ret; 0 1 2 3 4 5 6 7) };
    }
    #[cfg(not(target_arch = "aarch64"))]
    macro_rules! typed {
        ($ret:ty) => { call!($ret; 0 1 2 3 4 5) };
    }
    if result.float() {
        typed!(f64).to_bits() as i64
    } else {
        typed!(i64)
    }
}

/// Windows x64: the first four arguments go by position, each in the integer or the float
/// register of its place, and the others go to the stack in 8-byte slots.
#[cfg(target_arch = "x86_64")]
#[cfg_attr(not(windows), allow(dead_code))]
unsafe fn c_call_win64(at: usize, args: &[(i64, bool)], result: CLane) -> i64 {
    trait Word {
        fn word(v: i64) -> Self;
    }
    impl Word for i64 {
        fn word(v: i64) -> Self {
            v
        }
    }
    impl Word for f64 {
        fn word(v: i64) -> Self {
            f64::from_bits(v as u64)
        }
    }
    let mut a = [0i64; C_MAX_ARGS];
    let mut mask = 0;
    for (i, &(value, float)) in args.iter().enumerate() {
        a[i] = value;
        if float && i < 4 {
            mask |= 1 << i;
        }
    }
    macro_rules! typed {
        ($ret:ty) => {{
            macro_rules! call {
                ($a:ty, $b:ty, $c:ty, $d:ty) => {{
                    type F = unsafe extern "win64" fn(
                        $a,
                        $b,
                        $c,
                        $d,
                        i64,
                        i64,
                        i64,
                        i64,
                        i64,
                        i64,
                        i64,
                        i64,
                        i64,
                        i64,
                        i64,
                        i64,
                    ) -> $ret;
                    let p: F = unsafe { std::mem::transmute(at) };
                    unsafe {
                        p(
                            Word::word(a[0]),
                            Word::word(a[1]),
                            Word::word(a[2]),
                            Word::word(a[3]),
                            a[4],
                            a[5],
                            a[6],
                            a[7],
                            a[8],
                            a[9],
                            a[10],
                            a[11],
                            a[12],
                            a[13],
                            a[14],
                            a[15],
                        )
                    }
                }};
            }
            match mask {
                0 => call!(i64, i64, i64, i64),
                1 => call!(f64, i64, i64, i64),
                2 => call!(i64, f64, i64, i64),
                3 => call!(f64, f64, i64, i64),
                4 => call!(i64, i64, f64, i64),
                5 => call!(f64, i64, f64, i64),
                6 => call!(i64, f64, f64, i64),
                7 => call!(f64, f64, f64, i64),
                8 => call!(i64, i64, i64, f64),
                9 => call!(f64, i64, i64, f64),
                10 => call!(i64, f64, i64, f64),
                11 => call!(f64, f64, i64, f64),
                12 => call!(i64, i64, f64, f64),
                13 => call!(f64, i64, f64, f64),
                14 => call!(i64, f64, f64, f64),
                15 => call!(f64, f64, f64, f64),
                _ => unreachable!("four places"),
            }
        }};
    }
    if result.float() {
        typed!(f64).to_bits() as i64
    } else {
        typed!(i64)
    }
}

/// Zeroed memory with a fixed address, freed with the registry.
struct CBlock {
    at: *mut u8,
    layout: std::alloc::Layout,
}
// SAFETY: the registry owns the block, and is itself used behind a lock or on one thread.
unsafe impl Send for CBlock {}
impl CBlock {
    fn new(size: usize) -> Result<Self, String> {
        let layout = std::alloc::Layout::from_size_align(size.max(1), 16)
            .map_err(|_| "C: invalid memory size")?;
        // SAFETY: the layout is never empty.
        let at = unsafe { std::alloc::alloc_zeroed(layout) };
        if at.is_null() {
            return Err("C: out of memory".into());
        }
        Ok(Self { at, layout })
    }
}
impl Drop for CBlock {
    fn drop(&mut self) {
        // SAFETY: allocated in `new` with this layout, and freed once.
        unsafe { std::alloc::dealloc(self.at, self.layout) }
    }
}

// Callbacks: C calls one of these functions, which writes down its arguments and answers with the
// value chosen before. The Mikasa program reads them after the call that caused them returns.
struct CCallbackSlot {
    open: bool,
    result: i64,
    /// Calls to answer with `result`; after them the answer is `after`.
    limit: i64,
    after: i64,
    calls: i64,
    events: std::collections::VecDeque<[i64; 4]>,
}
static C_CALLBACK_SLOTS: [std::sync::Mutex<CCallbackSlot>; C_CALLBACKS] = [const {
    std::sync::Mutex::new(CCallbackSlot {
        open: false,
        result: 0,
        limit: 0,
        after: 0,
        calls: 0,
        events: std::collections::VecDeque::new(),
    })
}; C_CALLBACKS];

extern "C" fn c_trampoline<const N: usize>(a: i64, b: i64, c: i64, d: i64) -> i64 {
    let mut slot = C_CALLBACK_SLOTS[N]
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if !slot.open {
        return 0;
    }
    slot.calls = slot.calls.saturating_add(1);
    if slot.events.len() < C_CALLBACK_EVENTS {
        slot.events.push_back([a, b, c, d]);
    }
    if slot.calls <= slot.limit {
        slot.result
    } else {
        slot.after
    }
}
type CTrampoline = extern "C" fn(i64, i64, i64, i64) -> i64;
const C_TRAMPOLINES: [CTrampoline; C_CALLBACKS] = [
    c_trampoline::<0>,
    c_trampoline::<1>,
    c_trampoline::<2>,
    c_trampoline::<3>,
    c_trampoline::<4>,
    c_trampoline::<5>,
    c_trampoline::<6>,
    c_trampoline::<7>,
    c_trampoline::<8>,
    c_trampoline::<9>,
    c_trampoline::<10>,
    c_trampoline::<11>,
    c_trampoline::<12>,
    c_trampoline::<13>,
    c_trampoline::<14>,
    c_trampoline::<15>,
    c_trampoline::<16>,
    c_trampoline::<17>,
    c_trampoline::<18>,
    c_trampoline::<19>,
    c_trampoline::<20>,
    c_trampoline::<21>,
    c_trampoline::<22>,
    c_trampoline::<23>,
    c_trampoline::<24>,
    c_trampoline::<25>,
    c_trampoline::<26>,
    c_trampoline::<27>,
    c_trampoline::<28>,
    c_trampoline::<29>,
    c_trampoline::<30>,
    c_trampoline::<31>,
];

struct CGeneral {
    /// 0 when the function came from an address and not from a library here.
    library: i64,
    at: usize,
    signature: std::sync::Arc<CSignature>,
    pending: Vec<i64>,
}

#[derive(Default)]
struct CExtra {
    functions: BTreeMap<i64, CGeneral>,
    linked: BTreeMap<(i64, String), (CSignature, i64)>,
    systems: BTreeMap<String, i64>,
    blocks: BTreeMap<usize, CBlock>,
    callbacks: Vec<usize>,
}
impl Drop for CExtra {
    fn drop(&mut self) {
        for &n in &self.callbacks {
            let mut slot = C_CALLBACK_SLOTS[n]
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            slot.open = false;
            slot.events.clear();
        }
    }
}

fn c_export_name(symbol: &str) -> Result<(), String> {
    if symbol.is_empty()
        || symbol.len() > C_MAX_NAME
        || !symbol
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        || symbol.as_bytes()[0].is_ascii_digit()
    {
        return Err("C: invalid C export name".into());
    }
    Ok(())
}

impl CRegistry {
    /// A library of the operating system by its name (`user32`, `m`). Only the system's own
    /// folders are searched, never the current one or the program's.
    pub(crate) fn open_system(&mut self, name: &str) -> Result<i64, String> {
        if name.is_empty()
            || name.len() > 64
            || name.starts_with(['.', '-'])
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'+'))
        {
            return Err("C: invalid system library name".into());
        }
        if let Some(&id) = self.extra.systems.get(name) {
            return Ok(id);
        }
        if self.libraries.len() >= C_MAX_LIBS {
            return Err("C: too many live libraries".into());
        }
        let id = self.next_id()?;
        let library = c_load_system(name)?;
        self.libraries.insert(id, library);
        self.extra.systems.insert(name.to_owned(), id);
        self.next = id;
        Ok(id)
    }

    fn general(&mut self, library: i64, at: usize, signature: CSignature) -> Result<i64, String> {
        if self.functions.len() + self.extra.functions.len() >= C_MAX_GENERAL {
            return Err("C: too many live bindings".into());
        }
        let id = self.next_id()?;
        self.extra.functions.insert(
            id,
            CGeneral {
                library,
                at,
                signature: std::sync::Arc::new(signature),
                pending: Vec::new(),
            },
        );
        self.next = id;
        Ok(id)
    }

    /// The address of an exported function or variable.
    pub(crate) fn symbol(&self, library: i64, symbol: &str) -> Result<i64, String> {
        c_export_name(symbol)?;
        let lib = self
            .libraries
            .get(&library)
            .ok_or("C: invalid or closed library handle")?;
        // SAFETY: only the address is read here.
        let at = unsafe { lib.get::<*const u8>(symbol.as_bytes()) }
            .map_err(|err| format!("C: symbol lookup failed: {err}"))?;
        Ok(*at as usize as i64)
    }

    /// Binds a function with any mix of the types `CLane` knows.
    pub(crate) fn bind_signature(
        &mut self,
        library: i64,
        symbol: &str,
        signature: &str,
        linked: bool,
    ) -> Result<i64, String> {
        let signature = CSignature::parse(signature)?;
        let key = (library, symbol.to_owned());
        if linked {
            if let Some((prior, id)) = self.extra.linked.get(&key) {
                return if *prior == signature {
                    Ok(*id)
                } else {
                    Err("C: conflicting declarations for a linked symbol".into())
                };
            }
        }
        let at = self.symbol(library, symbol)? as usize;
        let id = self.general(library, at, signature.clone())?;
        if linked {
            self.extra.linked.insert(key, (signature, id));
        }
        Ok(id)
    }

    /// Binds a function pointer the C code gave.
    pub(crate) fn bind_address(&mut self, at: i64, signature: &str) -> Result<i64, String> {
        if at == 0 {
            return Err("C: null function pointer".into());
        }
        self.general(0, at as usize, CSignature::parse(signature)?)
    }

    /// Three arguments of a call that has more than `invoke_general` takes.
    pub(crate) fn push(&mut self, function: i64, values: [i64; 3]) -> Result<(), String> {
        let f = self
            .extra
            .functions
            .get_mut(&function)
            .ok_or("C: invalid or closed function handle")?;
        if f.pending.len() + 3 > f.signature.args.len() {
            let takes = f.signature.args.len();
            f.pending.clear();
            return Err(format!("C: this function takes {takes} arguments"));
        }
        f.pending.extend(values);
        Ok(())
    }

    /// Calls with the pushed arguments and then the first `count` of `values`.
    pub(crate) fn invoke_general(
        &mut self,
        function: i64,
        count: usize,
        values: [i64; 3],
    ) -> Result<i64, String> {
        let f = self
            .extra
            .functions
            .get_mut(&function)
            .ok_or("C: invalid or closed function handle")?;
        let mut args = std::mem::take(&mut f.pending);
        args.extend(&values[..count.min(3)]);
        let (at, signature, library) = (f.at, f.signature.clone(), f.library);
        if library != 0 && !self.libraries.contains_key(&library) {
            return Err("C: invalid or closed library handle".into());
        }
        // SAFETY: the program declared this signature and trusts the library. The library stays
        // loaded, because closing it needs this registry.
        unsafe { signature.call(at, &args) }
    }

    /// The call `invoke_general` would make, ready to run without the registry.
    pub(crate) fn take_general(
        &mut self,
        function: i64,
        count: usize,
        values: [i64; 3],
    ) -> Option<Box<dyn FnOnce() -> Result<i64, String> + Send>> {
        let f = self.extra.functions.get_mut(&function)?;
        if f.library != 0 && !self.libraries.contains_key(&f.library) {
            return None;
        }
        let mut args = std::mem::take(&mut f.pending);
        args.extend(&values[..count.min(3)]);
        let (at, signature) = (f.at, f.signature.clone());
        // SAFETY: as in `invoke_general`; the caller keeps the library loaded.
        Some(Box::new(move || unsafe { signature.call(at, &args) }))
    }

    pub(crate) fn alloc(&mut self, size: i64) -> Result<i64, String> {
        if !(0..=C_MAX_BLOCK).contains(&size) {
            return Err("C: invalid memory size".into());
        }
        if self.extra.blocks.len() >= C_MAX_BLOCKS {
            return Err("C: too many live memory blocks".into());
        }
        let block = CBlock::new(size as usize)?;
        let at = block.at as usize;
        self.extra.blocks.insert(at, block);
        Ok(at as i64)
    }
    pub(crate) fn free(&mut self, at: i64) -> Result<(), String> {
        self.extra
            .blocks
            .remove(&(at as usize))
            .map(|_| ())
            .ok_or_else(|| "C: this memory was not allocated here, or is already free".into())
    }

    /// `size` bytes at `at`: inside one block of this registry, or anywhere when `trusted`.
    fn range(&self, at: i64, size: usize, trusted: bool) -> Result<*mut u8, String> {
        let at = at as usize;
        let end = at.checked_add(size).ok_or("C: address overflow")?;
        if at < 4096 {
            return Err("C: null pointer access".into());
        }
        if let Some((&start, block)) = self.extra.blocks.range(..=at).next_back() {
            let limit = start + block.layout.size();
            if at < limit || (at == limit && size == 0) {
                return if end <= limit {
                    Ok(at as *mut u8)
                } else {
                    Err("C: access past the end of its memory block".into())
                };
            }
        }
        if trusted {
            Ok(at as *mut u8)
        } else {
            Err("C: address outside the memory allocated here; use a trusted pointer".into())
        }
    }

    pub(crate) fn read(&self, at: i64, lane: &str, trusted: bool) -> Result<i64, String> {
        let lane = CLane::parse(lane)?;
        self.read_lane(at, lane, trusted)
    }
    fn read_lane(&self, at: i64, lane: CLane, trusted: bool) -> Result<i64, String> {
        let size = lane.size();
        if size == 0 {
            return Err("C: void has no value".into());
        }
        let from = self.range(at, size, trusted)?;
        let mut bytes = [0u8; 8];
        // SAFETY: `range` checked it, or the program said to trust this address.
        unsafe { std::ptr::copy_nonoverlapping(from, bytes.as_mut_ptr(), size) };
        // The supported hosts are little endian.
        Ok(lane.decode(i64::from_le_bytes(bytes)))
    }
    pub(crate) fn write(
        &mut self,
        at: i64,
        lane: &str,
        value: i64,
        trusted: bool,
    ) -> Result<(), String> {
        let lane = CLane::parse(lane)?;
        let size = lane.size();
        if size == 0 {
            return Err("C: void has no value".into());
        }
        let bytes = lane.encode(value)?.to_le_bytes();
        let to = self.range(at, size, trusted)?;
        // SAFETY: as in `read_lane`.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), to, size) };
        Ok(())
    }

    /// Writes the text and its final zero, as UTF-8 or UTF-16. Gives the units without the zero.
    pub(crate) fn write_text(
        &mut self,
        at: i64,
        text: &str,
        wide: bool,
        trusted: bool,
    ) -> Result<i64, String> {
        let bytes: Vec<u8> = if wide {
            text.encode_utf16()
                .chain([0])
                .flat_map(u16::to_le_bytes)
                .collect()
        } else {
            text.bytes().chain([0]).collect()
        };
        let to = self.range(at, bytes.len(), trusted)?;
        // SAFETY: as in `read_lane`.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), to, bytes.len()) };
        Ok((bytes.len() / if wide { 2 } else { 1 }) as i64 - 1)
    }
    /// Reads up to `units` units, or to the first zero. Broken text becomes the replacement sign.
    pub(crate) fn read_text(
        &self,
        at: i64,
        units: i64,
        wide: bool,
        trusted: bool,
    ) -> Result<String, String> {
        let most = usize::try_from(units)
            .ok()
            .filter(|n| *n <= 1 << 22)
            .ok_or("C: invalid text length")?;
        let lane = if wide { CLane::U16 } else { CLane::U8 };
        let (mut narrow, mut wides) = (Vec::new(), Vec::new());
        for i in 0..most {
            let unit = self.read_lane(at + (i * lane.size()) as i64, lane, trusted)?;
            if unit == 0 {
                break;
            }
            if wide {
                wides.push(unit as u16);
            } else {
                narrow.push(unit as u8);
            }
        }
        Ok(if wide {
            String::from_utf16_lossy(&wides)
        } else {
            String::from_utf8_lossy(&narrow).into_owned()
        })
    }

    /// A C function that writes down up to four integer or pointer arguments. It answers
    /// `result` for the first `limit` calls and `after` for the others.
    pub(crate) fn callback(&mut self, result: i64, limit: i64, after: i64) -> Result<i64, String> {
        for (n, slot) in C_CALLBACK_SLOTS.iter().enumerate() {
            let mut slot = slot.lock().unwrap_or_else(|e| e.into_inner());
            if slot.open {
                continue;
            }
            *slot = CCallbackSlot {
                open: true,
                result,
                limit,
                after,
                calls: 0,
                events: Default::default(),
            };
            self.extra.callbacks.push(n);
            return Ok(n as i64 + 1);
        }
        Err("C: too many live callbacks".into())
    }
    fn slot(
        &self,
        id: i64,
    ) -> Result<(usize, std::sync::MutexGuard<'static, CCallbackSlot>), String> {
        let n = usize::try_from(id - 1)
            .ok()
            .filter(|n| self.extra.callbacks.contains(n))
            .ok_or("C: invalid or closed callback")?;
        Ok((
            n,
            C_CALLBACK_SLOTS[n]
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        ))
    }
    pub(crate) fn callback_address(&self, id: i64) -> Result<i64, String> {
        Ok(C_TRAMPOLINES[self.slot(id)?.0] as usize as i64)
    }
    /// Calls still to read.
    pub(crate) fn callback_waiting(&self, id: i64) -> Result<i64, String> {
        Ok(self.slot(id)?.1.events.len() as i64)
    }
    pub(crate) fn callback_calls(&self, id: i64) -> Result<i64, String> {
        Ok(self.slot(id)?.1.calls)
    }
    /// An argument of the oldest call.
    pub(crate) fn callback_argument(&self, id: i64, index: i64) -> Result<i64, String> {
        let slot = self.slot(id)?.1;
        let event = slot.events.front().ok_or("C: no callback call to read")?;
        usize::try_from(index)
            .ok()
            .and_then(|i| event.get(i).copied())
            .ok_or_else(|| "C: a callback keeps four arguments".into())
    }
    pub(crate) fn callback_next(&self, id: i64) -> Result<(), String> {
        self.slot(id)?.1.events.pop_front();
        Ok(())
    }
    /// The C side must not call it any more.
    pub(crate) fn callback_close(&mut self, id: i64) -> Result<(), String> {
        let (n, mut slot) = self.slot(id)?;
        slot.open = false;
        slot.events.clear();
        drop(slot);
        self.extra.callbacks.retain(|&c| c != n);
        Ok(())
    }
}

const C_MAX_GENERAL: usize = 4096;

#[cfg(windows)]
fn c_load_system(name: &str) -> Result<Library, String> {
    use libloading::os::windows;
    const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x800;
    let file = if name.to_ascii_lowercase().ends_with(".dll") {
        name.to_owned()
    } else {
        format!("{name}.dll")
    };
    // SAFETY: only a library from System32 can load.
    unsafe { windows::Library::load_with_flags(&file, LOAD_LIBRARY_SEARCH_SYSTEM32) }
        .map(Library::from)
        .map_err(|e| format!("C: system library {name}: {e}"))
}
#[cfg(not(windows))]
fn c_load_system(name: &str) -> Result<Library, String> {
    let mut tries = Vec::new();
    if name.contains(".so") || name.ends_with(".dylib") {
        tries.push(name.to_owned());
    } else if cfg!(target_vendor = "apple") {
        tries.push(format!("/usr/lib/lib{name}.dylib"));
        tries.push(format!(
            "/System/Library/Frameworks/{name}.framework/{name}"
        ));
    } else {
        // Without the development packages only the versioned file exists.
        tries.extend((0..=9).rev().map(|n| format!("lib{name}.so.{n}")));
        tries.push(format!("lib{name}.so"));
    }
    let mut last = String::new();
    for file in tries {
        // SAFETY: the program asked for this library of the system by name.
        match unsafe { Library::new(&file) } {
            Ok(library) => return Ok(library),
            Err(e) => last = e.to_string(),
        }
    }
    Err(format!("C: system library {name}: {last}"))
}

#[cfg(test)]
pub(crate) fn callback_at(at: i64) -> CTrampoline {
    *C_TRAMPOLINES
        .iter()
        .find(|f| **f as usize as i64 == at)
        .expect("a callback address")
}

// Both calling conventions run on any x86-64 host, so Linux checks the Windows one too.
#[cfg(all(test, target_arch = "x86_64"))]
mod abi_tests {
    use super::*;

    macro_rules! mixed {
        ($name:ident, $abi:literal) => {
            #[allow(clippy::too_many_arguments)]
            extern $abi fn $name(a: f32, b: i32, c: f64, d: u8, e: f64, f: i64, g: f32, h: i16, i: f64, j: u32) -> f64 {
                f64::from(a) + f64::from(b) * 10.0 + c * 100.0 + f64::from(d) * 1e3 + e * 1e4
                    + f as f64 * 1e5 + f64::from(g) * 1e6 + f64::from(h) * 1e7 + i * 1e8 + f64::from(j) * 1e9
            }
        };
    }
    mixed!(mixed_c, "C");
    mixed!(mixed_win64, "win64");
    extern "win64" fn narrow(a: i64, b: f32) -> i32 {
        a as i32 * b as i32
    }

    #[test]
    fn mixed_arguments_reach_their_places_in_both_conventions() {
        let signature = CSignature::parse("f64(f32,i32,f64,u8,f64,i64,f32,i16,f64,u32)").unwrap();
        let bits = |v: f64| v.to_bits() as i64;
        let bits32 = |v: f32| i64::from(v.to_bits());
        let values = [
            bits32(1.0),
            -2,
            bits(3.0),
            4,
            bits(-5.0),
            6,
            bits32(7.0),
            -8,
            bits(9.0),
            1,
        ];
        let expected = mixed_c(1.0, -2, 3.0, 4, -5.0, 6, 7.0, -8, 9.0, 1);
        // SAFETY: the signature is the one declared above.
        let here = unsafe { signature.call(mixed_c as *const () as usize, &values) }.unwrap();
        assert_eq!(f64::from_bits(here as u64), expected);
        let words: Vec<_> = signature
            .args
            .iter()
            .zip(values)
            .map(|(l, v)| (v, l.float()))
            .collect();
        // SAFETY: as above, in the Windows convention.
        let there = unsafe { c_call_win64(mixed_win64 as *const () as usize, &words, CLane::F64) };
        assert_eq!(f64::from_bits(there as u64), expected);
        let there = unsafe {
            c_call_win64(
                narrow as *const () as usize,
                &[(6, false), (bits32(-7.0), true)],
                CLane::I32,
            )
        };
        assert_eq!(CLane::I32.decode(there), -42);
    }

    #[test]
    fn interop_library_uses_build_path_when_it_still_exists() {
        let dir = std::env::temp_dir().join(format!(
            "mikasa-interop-resolve-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let primary = dir.join("mika_bridge_example.so");
        std::fs::write(&primary, b"primary").unwrap();
        if let Some(exe) = std::env::current_exe().ok() {
            if let Some(parent) = exe.parent() {
                let beside = parent.join(primary.file_name().unwrap());
                let _ = std::fs::remove_file(&beside);
                std::fs::write(&beside, b"beside").unwrap();
                let resolved = resolve_trusted_library(&primary).unwrap();
                assert_eq!(resolved, primary.canonicalize().unwrap());
                let _ = std::fs::remove_file(&beside);
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn interop_library_falls_back_beside_the_executable() {
        let dir = std::env::temp_dir().join(format!(
            "mikasa-interop-fallback-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let primary = dir.join("mika_bridge_missing.so");
        if let Some(exe) = std::env::current_exe().ok() {
            if let Some(parent) = exe.parent() {
                let beside = parent.join(primary.file_name().unwrap());
                let _ = std::fs::remove_file(&beside);
                std::fs::write(&beside, b"beside").unwrap();
                let resolved = resolve_trusted_library(&primary).unwrap();
                assert_eq!(resolved, beside.canonicalize().unwrap());
                let _ = std::fs::remove_file(&beside);
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn signatures_are_checked_before_a_call() {
        for bad in [
            "i32",
            "i32(",
            "i32(x)",
            "i32(void)",
            "(i32)",
            "i32(i32,)",
            &format!("i32({})", vec!["i32"; 17].join(",")),
        ] {
            assert!(CSignature::parse(bad).is_err(), "{bad}");
        }
        assert!(CLane::U8.encode(256).is_err() && CLane::U8.encode(-1).is_err());
        assert_eq!(CLane::I8.decode(0xff), -1);
        assert_eq!(CLane::Bool.decode(0xff00), 0);
    }
}
