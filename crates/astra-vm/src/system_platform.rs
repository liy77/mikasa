//! Read-only operating-system ABI adapters. Raw OS pointers are never passed
//! to guest code. Each FFI invocation is confined to its target-specific branch.
const INVALID: i64 = -1;
const OS_ERROR: i64 = -5;
const LIMIT: i64 = -9;
#[cfg(any(target_os = "macos", target_os = "ios", target_os = "android"))]
const ENCODING: i64 = -10;
const UNSUPPORTED: i64 = -11;

#[cfg(any(
    windows,
    target_os = "linux",
    target_os = "android",
    target_os = "macos",
    target_os = "ios"
))]
fn checked_i64<T: TryInto<i64>>(value: T) -> Result<i64, i64> {
    // libc ABI integer widths vary by architecture and operating system.
    value.try_into().map_err(|_| LIMIT)
}

pub(crate) const fn abi_id() -> i64 {
    if cfg!(windows) {
        1
    } else if cfg!(target_os = "macos") {
        2
    } else if cfg!(target_os = "ios") {
        3
    } else if cfg!(target_os = "android") {
        4
    } else if cfg!(target_os = "linux") {
        5
    } else {
        0
    }
}

#[cfg(windows)]
fn system_info() -> windows_sys::Win32::System::SystemInformation::SYSTEM_INFO {
    use windows_sys::Win32::System::SystemInformation::{GetNativeSystemInfo, SYSTEM_INFO};
    // SAFETY: SYSTEM_INFO permits zero initialization; GetNativeSystemInfo
    // writes the caller-owned structure, including the architecture union.
    unsafe {
        let mut info: SYSTEM_INFO = std::mem::zeroed();
        GetNativeSystemInfo(&mut info);
        info
    }
}

#[cfg(windows)]
fn page_size() -> Result<i64, i64> {
    let value = i64::from(system_info().dwPageSize);
    if value > 0 {
        Ok(value)
    } else {
        Err(OS_ERROR)
    }
}
#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "macos",
    target_os = "ios"
))]
fn page_size() -> Result<i64, i64> {
    // SAFETY: sysconf takes a platform-defined integer selector.
    let value = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if value > 0 {
        checked_i64(value)
    } else {
        Err(OS_ERROR)
    }
}
#[cfg(not(any(
    windows,
    target_os = "linux",
    target_os = "android",
    target_os = "macos",
    target_os = "ios"
)))]
fn page_size() -> Result<i64, i64> {
    Err(UNSUPPORTED)
}

#[cfg(windows)]
fn thread_id() -> Result<i64, i64> {
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    // SAFETY: no pointer arguments; queries only the calling host thread.
    Ok(i64::from(unsafe { GetCurrentThreadId() }))
}
#[cfg(any(target_os = "linux", target_os = "android"))]
fn thread_id() -> Result<i64, i64> {
    // SAFETY: gettid takes no arguments; on these kernels the libc syscall
    // wrapper receives exactly the architecture's gettid syscall identifier.
    let value = unsafe { libc::syscall(libc::SYS_gettid) };
    if value > 0 {
        checked_i64(value)
    } else {
        Err(OS_ERROR)
    }
}
#[cfg(any(target_os = "macos", target_os = "ios"))]
fn thread_id() -> Result<i64, i64> {
    let mut value: u64 = 0;
    // SAFETY: pthread_self selects the calling thread; value is a valid
    // writable uint64_t for the duration of the call.
    let status = unsafe { libc::pthread_threadid_np(libc::pthread_self(), &mut value) };
    if status == 0 && value > 0 {
        checked_i64(value)
    } else {
        Err(OS_ERROR)
    }
}
#[cfg(not(any(
    windows,
    target_os = "linux",
    target_os = "android",
    target_os = "macos",
    target_os = "ios"
)))]
fn thread_id() -> Result<i64, i64> {
    Err(UNSUPPORTED)
}

#[cfg(windows)]
fn win32(op: i64) -> Result<i64, i64> {
    use windows_sys::Win32::System::SystemInformation::GetTickCount64;
    match op {
        1404 => Ok(i64::from(system_info().dwAllocationGranularity)),
        // SAFETY: GetNativeSystemInfo initialized the processor architecture
        // member of the SYSTEM_INFO union.
        1405 => Ok(i64::from(unsafe {
            system_info().Anonymous.Anonymous.wProcessorArchitecture
        })),
        // SAFETY: no arguments or pointers; kernel uptime counter.
        1406 => i64::try_from(unsafe { GetTickCount64() }).map_err(|_| LIMIT),
        _ => Err(INVALID),
    }
}
#[cfg(not(windows))]
fn win32(_op: i64) -> Result<i64, i64> {
    Err(UNSUPPORTED)
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
fn apple_machine() -> Result<Vec<u8>, i64> {
    // SAFETY: uname writes a caller-owned struct with bounded char arrays.
    // Zero initialization is valid for the C structure.
    let mut name: libc::utsname = unsafe { std::mem::zeroed() };
    if unsafe { libc::uname(&mut name) } != 0 {
        return Err(OS_ERROR);
    }
    let bytes: Vec<u8> = name.machine.iter().map(|value| *value as u8).collect();
    let n = bytes.iter().position(|byte| *byte == 0).ok_or(ENCODING)?;
    let bytes = bytes.get(..n).ok_or(ENCODING)?;
    std::str::from_utf8(bytes).map_err(|_| ENCODING)?;
    if bytes.is_empty() {
        return Err(OS_ERROR);
    }
    Ok(bytes.to_vec())
}
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
fn apple_machine() -> Result<Vec<u8>, i64> {
    Err(UNSUPPORTED)
}

pub(crate) fn machine(op: i64) -> Result<Vec<u8>, i64> {
    if (op == 1407 && cfg!(target_os = "macos")) || (op == 1408 && cfg!(target_os = "ios")) {
        apple_machine()
    } else {
        Err(UNSUPPORTED)
    }
}

#[cfg(target_os = "android")]
fn android_sdk() -> Result<i64, i64> {
    let bytes = android_property(c"ro.build.version.sdk")?;
    let text = std::str::from_utf8(&bytes).map_err(|_| ENCODING)?;
    if !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ENCODING);
    }
    let sdk = text.parse::<i64>().map_err(|_| LIMIT)?;
    if sdk > 0 {
        Ok(sdk)
    } else {
        Err(OS_ERROR)
    }
}
#[cfg(not(target_os = "android"))]
fn android_sdk() -> Result<i64, i64> {
    Err(UNSUPPORTED)
}

#[cfg(target_os = "linux")]
fn linux_identity(op: i64) -> Result<i64, i64> {
    // SAFETY: getuid/getgid have no pointer arguments or side effects.
    Ok(i64::from(unsafe {
        if op == 1410 {
            libc::getuid()
        } else {
            libc::getgid()
        }
    }))
}
#[cfg(not(target_os = "linux"))]
fn linux_identity(_op: i64) -> Result<i64, i64> {
    Err(UNSUPPORTED)
}

// All of these values describe the broker, not the emitted guest process.
#[cfg(windows)]
fn win32_advanced(op: i64) -> Result<i64, i64> {
    use windows_sys::Win32::System::{
        Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
    };
    match op {
        1412 | 1413 => {
            let mut value = 0i64;
            // SAFETY: the Win32 functions take writable 64-bit LARGE_INTEGER storage.
            let ok = unsafe {
                if op == 1412 {
                    QueryPerformanceCounter(&mut value)
                } else {
                    QueryPerformanceFrequency(&mut value)
                }
            };
            if ok != 0 && value >= 0 && (op != 1413 || value > 0) {
                Ok(value)
            } else {
                Err(OS_ERROR)
            }
        }
        1414 | 1415 => {
            // SAFETY: MEMORYSTATUSEX is a C struct of integer fields; the
            // required length is set before GlobalMemoryStatusEx fills it.
            let mut info: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
            info.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
            if unsafe { GlobalMemoryStatusEx(&mut info) } == 0 {
                return Err(OS_ERROR);
            }
            let value = if op == 1414 {
                info.ullTotalPhys
            } else {
                info.ullAvailPhys
            };
            checked_i64(value)
        }
        _ => Err(INVALID),
    }
}
#[cfg(not(windows))]
fn win32_advanced(_op: i64) -> Result<i64, i64> {
    Err(UNSUPPORTED)
}

#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "macos",
    target_os = "ios"
))]
fn clock_ns(clock: libc::clockid_t) -> Result<i64, i64> {
    // SAFETY: clock_gettime writes an initialized timespec to this valid
    // pointer. The clock selector is a host-side constant, never guest data.
    let mut ts: libc::timespec = unsafe { std::mem::zeroed() };
    if unsafe { libc::clock_gettime(clock, &mut ts) } != 0 {
        return Err(OS_ERROR);
    }
    let secs = checked_i64(ts.tv_sec)?;
    let nanos = checked_i64(ts.tv_nsec)?;
    if secs < 0 || !(0..1_000_000_000).contains(&nanos) {
        return Err(OS_ERROR);
    }
    secs.checked_mul(1_000_000_000)
        .and_then(|v| v.checked_add(nanos))
        .ok_or(LIMIT)
}

#[cfg(target_os = "linux")]
fn linux_advanced(op: i64) -> Result<i64, i64> {
    match op {
        // SAFETY: these identity calls take no arguments.
        1416 => Ok(i64::from(unsafe { libc::geteuid() })),
        1417 => Ok(i64::from(unsafe { libc::getegid() })),
        1418 => clock_ns(libc::CLOCK_BOOTTIME),
        1419..=1421 => {
            let mut loads = [0.0f64; 3];
            // SAFETY: storage for exactly three doubles, as requested.
            let count = unsafe { libc::getloadavg(loads.as_mut_ptr(), loads.len() as i32) };
            let index = (op - 1419) as usize;
            if count <= index as i32 {
                return Err(OS_ERROR);
            }
            let scaled = (loads[index] * 1000.0).round();
            if !scaled.is_finite() || scaled < 0.0 {
                return Err(OS_ERROR);
            }
            if scaled >= (i64::MAX as f64) {
                return Err(LIMIT);
            }
            Ok(scaled as i64)
        }
        _ => Err(INVALID),
    }
}
#[cfg(not(target_os = "linux"))]
fn linux_advanced(_op: i64) -> Result<i64, i64> {
    Err(UNSUPPORTED)
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
fn apple_sysctl_bytes<const N: usize>(name: &std::ffi::CStr) -> Result<[u8; N], i64> {
    let mut bytes = [0u8; N];
    let mut size = N;
    // SAFETY: a NUL-terminated name, writable N-byte storage and length;
    // null new value with size zero makes this a read-only query.
    let status = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            bytes.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if status != 0 || size != N {
        Err(OS_ERROR)
    } else {
        Ok(bytes)
    }
}
#[cfg(any(target_os = "macos", target_os = "ios"))]
fn apple_advanced(op: i64) -> Result<i64, i64> {
    match op {
        1422 => {
            i64::try_from(u64::from_ne_bytes(apple_sysctl_bytes(c"hw.memsize")?)).map_err(|_| LIMIT)
        }
        1423 => Ok(i64::from(u32::from_ne_bytes(apple_sysctl_bytes(
            c"hw.logicalcpu",
        )?))),
        1424 => Ok(i64::from(u32::from_ne_bytes(apple_sysctl_bytes(
            c"hw.physicalcpu",
        )?))),
        1425 => clock_ns(libc::CLOCK_UPTIME_RAW),
        _ => Err(INVALID),
    }
}
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
fn apple_advanced(_op: i64) -> Result<i64, i64> {
    Err(UNSUPPORTED)
}

#[cfg(target_os = "android")]
fn android_advanced(op: i64) -> Result<i64, i64> {
    match op {
        1426 => clock_ns(libc::CLOCK_BOOTTIME),
        // SAFETY: getuid takes no arguments.
        1427 => Ok(i64::from(unsafe { libc::getuid() })),
        _ => Err(INVALID),
    }
}
#[cfg(not(target_os = "android"))]
fn android_advanced(_op: i64) -> Result<i64, i64> {
    Err(UNSUPPORTED)
}

#[cfg(target_os = "android")]
fn android_property(name: &std::ffi::CStr) -> Result<Vec<u8>, i64> {
    let mut value = [0u8; libc::PROP_VALUE_MAX as usize];
    // SAFETY: fixed NUL-terminated property key and PROP_VALUE_MAX writable bytes.
    let length = unsafe { libc::__system_property_get(name.as_ptr(), value.as_mut_ptr().cast()) };
    let n = usize::try_from(length).map_err(|_| OS_ERROR)?;
    if n == 0 || n >= value.len() {
        return Err(OS_ERROR);
    }
    let bytes = &value[..n];
    std::str::from_utf8(bytes).map_err(|_| ENCODING)?;
    Ok(bytes.to_vec())
}
#[cfg(target_os = "android")]
fn android_text(op: i64) -> Result<Vec<u8>, i64> {
    match op {
        1428 => android_property(c"ro.build.version.release"),
        1429 => android_property(c"ro.product.cpu.abi"),
        _ => Err(INVALID),
    }
}
#[cfg(not(target_os = "android"))]
fn android_text(_op: i64) -> Result<Vec<u8>, i64> {
    Err(UNSUPPORTED)
}

pub(crate) fn text(op: i64) -> Result<Vec<u8>, i64> {
    match op {
        1407 | 1408 => machine(op),
        1428 | 1429 => android_text(op),
        _ => Err(INVALID),
    }
}

// POSIX current-process resource accounting, never another PID. The OS
// reports the counters as a single snapshot. Convert timeval and RSS units
// before publishing any output; an unsupported host is explicit.
#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "macos",
    target_os = "ios"
))]
pub(crate) fn process_usage() -> Result<[i64; 9], i64> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
    // SAFETY: getrusage initializes the caller-owned structure on success.
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) } != 0 {
        return Err(OS_ERROR);
    }
    let usage = unsafe { usage.assume_init() };
    fn nanos(t: libc::timeval) -> Result<i64, i64> {
        let sec = i128::from(t.tv_sec);
        let micros = i128::from(t.tv_usec);
        if sec < 0 || !(0..1_000_000).contains(&micros) {
            return Err(OS_ERROR);
        }
        checked_i64(sec * 1_000_000_000 + micros * 1_000)
    }
    fn nonnegative<T: TryInto<i64>>(n: T) -> Result<i64, i64> {
        let n = checked_i64(n)?;
        if n < 0 {
            Err(OS_ERROR)
        } else {
            Ok(n)
        }
    }
    let peak = nonnegative(usage.ru_maxrss)?;
    // Darwin reports bytes; Linux and Android report KiB.
    let peak = if cfg!(any(target_os = "linux", target_os = "android")) {
        peak.checked_mul(1024).ok_or(LIMIT)?
    } else {
        peak
    };
    Ok([
        nanos(usage.ru_utime)?,
        nanos(usage.ru_stime)?,
        peak,
        nonnegative(usage.ru_minflt)?,
        nonnegative(usage.ru_majflt)?,
        nonnegative(usage.ru_nvcsw)?,
        nonnegative(usage.ru_nivcsw)?,
        nonnegative(usage.ru_inblock)?,
        nonnegative(usage.ru_oublock)?,
    ])
}
#[cfg(not(any(
    target_os = "linux",
    target_os = "android",
    target_os = "macos",
    target_os = "ios"
)))]
pub(crate) fn process_usage() -> Result<[i64; 9], i64> {
    Err(UNSUPPORTED)
}

// Explicit path, read-only metadata, no directory walking or content reads.
#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "macos",
    target_os = "ios"
))]
pub(crate) fn filesystem_usage(path: &str) -> Result<[i64; 6], i64> {
    if path.is_empty() || path.len() > 4096 || !std::path::Path::new(path).is_absolute() {
        return Err(INVALID);
    }
    let path = std::ffi::CString::new(path).map_err(|_| INVALID)?;
    let mut stats = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: both pointers refer to valid caller-owned strings/structures.
    if unsafe { libc::statvfs(path.as_ptr(), stats.as_mut_ptr()) } != 0 {
        return Err(OS_ERROR);
    }
    let stats = unsafe { stats.assume_init() };
    let block = if stats.f_frsize == 0 {
        stats.f_bsize
    } else {
        stats.f_frsize
    };
    let bytes = |count: u128| -> Result<i64, i64> {
        checked_i64(count.checked_mul(block as u128).ok_or(LIMIT)?)
    };
    if block == 0 {
        return Err(OS_ERROR);
    }
    Ok([
        checked_i64(block)?,
        bytes(stats.f_blocks as u128)?,
        bytes(stats.f_bfree as u128)?,
        bytes(stats.f_bavail as u128)?,
        checked_i64(stats.f_files)?,
        checked_i64(stats.f_favail)?,
    ])
}
#[cfg(not(any(
    target_os = "linux",
    target_os = "android",
    target_os = "macos",
    target_os = "ios"
)))]
pub(crate) fn filesystem_usage(_path: &str) -> Result<[i64; 6], i64> {
    Err(UNSUPPORTED)
}

pub(crate) fn scalar(op: i64) -> Result<i64, i64> {
    match op {
        1400 => Ok(abi_id()),
        1401 => Ok(i64::from(usize::BITS)),
        1402 => page_size(),
        1403 => thread_id(),
        1404..=1406 => win32(op),
        1409 => android_sdk(),
        1410..=1411 => linux_identity(op),
        1412..=1415 => win32_advanced(op),
        1416..=1421 => linux_advanced(op),
        1422..=1425 => apple_advanced(op),
        1426..=1427 => android_advanced(op),
        _ => Err(INVALID),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_abi_queries_are_real_and_target_qualified() {
        assert_eq!(scalar(1400), Ok(abi_id()));
        assert_eq!(scalar(1401), Ok(i64::from(usize::BITS)));
        if abi_id() != 0 {
            assert!(scalar(1402).unwrap() > 0);
            assert!(scalar(1403).unwrap() > 0);
        } else {
            assert_eq!(scalar(1402), Err(UNSUPPORTED));
            assert_eq!(scalar(1403), Err(UNSUPPORTED));
        }
        if !cfg!(windows) {
            for op in 1404..=1406 {
                assert_eq!(scalar(op), Err(UNSUPPORTED));
            }
        }
        if !cfg!(target_os = "macos") {
            assert_eq!(machine(1407), Err(UNSUPPORTED));
        }
        if !cfg!(target_os = "ios") {
            assert_eq!(machine(1408), Err(UNSUPPORTED));
        }
        if !cfg!(target_os = "android") {
            assert_eq!(scalar(1409), Err(UNSUPPORTED));
        }
        if !cfg!(target_os = "linux") {
            assert_eq!(scalar(1410), Err(UNSUPPORTED));
            assert_eq!(scalar(1411), Err(UNSUPPORTED));
        }
        assert_eq!(scalar(1500), Err(INVALID));
    }

    #[test]
    fn advanced_platform_queries_are_gated() {
        if !cfg!(windows) {
            for op in 1412..=1415 {
                assert_eq!(scalar(op), Err(UNSUPPORTED));
            }
        } else {
            assert!(scalar(1413).unwrap() > 0);
        }
        if !cfg!(target_os = "linux") {
            for op in 1416..=1421 {
                assert_eq!(scalar(op), Err(UNSUPPORTED));
            }
        }
        if !cfg!(any(target_os = "macos", target_os = "ios")) {
            for op in 1422..=1425 {
                assert_eq!(scalar(op), Err(UNSUPPORTED));
            }
        }
        if !cfg!(target_os = "android") {
            for op in 1426..=1427 {
                assert_eq!(scalar(op), Err(UNSUPPORTED));
            }
            assert_eq!(text(1428), Err(UNSUPPORTED));
            assert_eq!(text(1429), Err(UNSUPPORTED));
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_advanced_returns_live_kernel_values() {
        assert_eq!(scalar(1416), Ok(i64::from(unsafe { libc::geteuid() })));
        assert_eq!(scalar(1417), Ok(i64::from(unsafe { libc::getegid() })));
        let start = scalar(1418).unwrap();
        assert!(start > 0 && scalar(1418).unwrap() >= start);
        for op in 1419..=1421 {
            assert!(scalar(op).unwrap() >= 0);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_matches_kernel_identity() {
        assert_eq!(scalar(1410), Ok(i64::from(unsafe { libc::getuid() })));
        assert_eq!(scalar(1411), Ok(i64::from(unsafe { libc::getgid() })));
        assert_eq!(
            scalar(1403),
            Ok(unsafe { libc::syscall(libc::SYS_gettid) } as i64)
        );
        assert_eq!(
            scalar(1402),
            Ok(unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as i64)
        );
    }
}
