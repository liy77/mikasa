//! CPU information and bounded calling-thread affinity. CPU sample indexes
//! are sysinfo indexes, not necessarily OS affinity processor IDs.
use crate::cpu_platform::{self, AffinityError};
use serde_json::{json, Value};
use std::{
    io,
    thread::{self, ThreadId},
    time::Instant,
};
use sysinfo::{System, MINIMUM_CPU_UPDATE_INTERVAL};

const INVALID: i64 = -1;
const PERMISSION: i64 = -3;
const OS: i64 = -5;
const CAPACITY: i64 = -6;
const LIMIT: i64 = -9;
const MISSING: i64 = -11;
const UNREADY: i64 = -12;
const UNSUPPORTED: i64 = -13;
const MAX_IDS: usize = 1024;

type R<T> = Result<T, i64>;

struct Sample {
    sys: System,
    last: Instant,
    ready: bool,
}

impl Sample {
    fn new() -> R<Self> {
        if !sysinfo::IS_SUPPORTED_SYSTEM {
            return Err(MISSING);
        }
        let mut sys = System::new();
        sys.refresh_cpu_all();
        if sys.cpus().is_empty() {
            return Err(MISSING);
        }
        Ok(Self {
            sys,
            last: Instant::now(),
            ready: false,
        })
    }

    fn refresh(&mut self) -> R<i64> {
        if self.last.elapsed() < MINIMUM_CPU_UPDATE_INTERVAL {
            return Err(UNREADY);
        }
        self.sys.refresh_cpu_all();
        self.last = Instant::now();
        self.ready = true;
        Ok(0)
    }

    fn core(&self, index: i64) -> R<&sysinfo::Cpu> {
        let index = usize::try_from(index).map_err(|_| INVALID)?;
        self.sys.cpus().get(index).ok_or(INVALID)
    }

    fn usage(&self, value: f32) -> R<i64> {
        if !self.ready {
            return Err(UNREADY);
        }
        if !value.is_finite() || !(0.0..=100.0).contains(&value) {
            return Err(MISSING);
        }
        Ok((value * 100.0).round() as i64)
    }

    fn core_json(&self, index: usize, core: &sysinfo::Cpu) -> Value {
        json!({
            "sample_index": index,
            "name": optional_text(core.name()),
            "brand": optional_text(core.brand()),
            "vendor_id": optional_text(core.vendor_id()),
            "frequency_mhz": nonzero_frequency(core.frequency()).ok(),
            "usage_basis_points": self.usage(core.cpu_usage()).ok()
        })
    }

    fn snapshot_json(&self) -> Value {
        let cpu: Vec<_> = self
            .sys
            .cpus()
            .iter()
            .enumerate()
            .map(|(i, c)| self.core_json(i, c))
            .collect();
        json!({
            "architecture": std::env::consts::ARCH,
            "host_architecture": System::cpu_arch(),
            "logical_count": cpu.len(),
            "physical_count": System::physical_core_count(),
            "available_parallelism": thread::available_parallelism().ok().map(|n| n.get()),
            "global_usage_basis_points": self.usage(self.sys.global_cpu_usage()).ok(),
            "usage_ready": self.ready,
            "minimum_sample_interval_ms": MINIMUM_CPU_UPDATE_INTERVAL.as_millis(),
            "features": detected_features(),
            "cpus": cpu
        })
    }
}

fn optional_text(s: &str) -> Option<&str> {
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}
fn nonzero_frequency(v: u64) -> R<i64> {
    if v == 0 {
        Err(MISSING)
    } else {
        i64::try_from(v).map_err(|_| LIMIT)
    }
}
fn count(n: usize) -> R<i64> {
    i64::try_from(n).map_err(|_| LIMIT)
}

const FEATURE_NAMES: &[&str] = &[
    "sse",
    "sse2",
    "sse3",
    "ssse3",
    "sse4.1",
    "sse4.2",
    "popcnt",
    "aes",
    "pclmulqdq",
    "avx",
    "avx2",
    "fma",
    "bmi1",
    "bmi2",
    "lzcnt",
    "adx",
    "rdrand",
    "rdseed",
    "sha",
    "avx512f",
    "avx512bw",
    "avx512vl",
    "fp",
    "neon",
    "sha2",
    "crc",
    "lse",
    "dotprod",
    "sve",
];

fn feature_available(name: &str) -> R<bool> {
    if !FEATURE_NAMES.contains(&name) {
        return Err(INVALID);
    }
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        macro_rules! detect {
            ($($f:tt),*) => { match name { $($f => std::is_x86_feature_detected!($f),)* _ => false } };
        }
        Ok(detect!(
            "sse",
            "sse2",
            "sse3",
            "ssse3",
            "sse4.1",
            "sse4.2",
            "popcnt",
            "aes",
            "pclmulqdq",
            "avx",
            "avx2",
            "fma",
            "bmi1",
            "bmi2",
            "lzcnt",
            "adx",
            "rdrand",
            "rdseed",
            "sha",
            "avx512f",
            "avx512bw",
            "avx512vl"
        ))
    }
    #[cfg(target_arch = "aarch64")]
    {
        macro_rules! detect {
            ($($f:tt),*) => { match name { $($f => std::arch::is_aarch64_feature_detected!($f),)* _ => false } };
        }
        Ok(detect!(
            "fp", "neon", "aes", "sha2", "crc", "lse", "dotprod", "sve"
        ))
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64", target_arch = "aarch64")))]
    Err(UNSUPPORTED)
}

fn detected_features() -> Vec<&'static str> {
    FEATURE_NAMES
        .iter()
        .copied()
        .filter(|name| feature_available(name) == Ok(true))
        .collect()
}

fn range(bank: &[u8], off: i64, len: i64) -> R<std::ops::Range<usize>> {
    let off = usize::try_from(off).map_err(|_| INVALID)?;
    let len = usize::try_from(len).map_err(|_| INVALID)?;
    let end = off
        .checked_add(len)
        .filter(|end| *end <= bank.len())
        .ok_or(INVALID)?;
    Ok(off..end)
}

fn output(bank: &mut [u8], off: i64, cap: i64, bytes: &[u8]) -> R<i64> {
    let dst = range(bank, off, cap)?;
    if bytes.len() > dst.len() {
        return Err(CAPACITY);
    }
    bank[dst.start..dst.start + bytes.len()].copy_from_slice(bytes);
    count(bytes.len())
}

fn json_output(bank: &mut [u8], off: i64, cap: i64, value: Value) -> R<i64> {
    let bytes = serde_json::to_vec(&value).map_err(|_| LIMIT)?;
    output(bank, off, cap, &bytes)
}

fn affinity_error(err: AffinityError) -> i64 {
    match err {
        AffinityError::Unsupported => UNSUPPORTED,
        AffinityError::Invalid => INVALID,
        AffinityError::Os(e) if e.kind() == io::ErrorKind::PermissionDenied => PERMISSION,
        AffinityError::Os(_) => OS,
    }
}

struct SavedAffinity {
    thread: ThreadId,
    original: Vec<usize>,
}

pub(crate) struct CpuState {
    sample: Option<Sample>,
    enabled: bool,
    saved: Option<SavedAffinity>,
}

impl Default for CpuState {
    fn default() -> Self {
        Self {
            sample: None,
            enabled: true,
            saved: None,
        }
    }
}

impl CpuState {
    // Hosted AOT uses a broker process/thread, not the language execution
    // thread. The launcher must call this before dispatching CPU operations.
    pub(crate) fn disable_affinity(&mut self) {
        // Normally called before the first service invocation. If reused,
        // try restoring any prior selection before disabling.
        if self.saved.is_some() {
            let _ = self.restore();
        }
        self.enabled = false;
    }

    fn sample(&mut self) -> R<&mut Sample> {
        if self.sample.is_none() {
            self.sample = Some(Sample::new()?);
        }
        self.sample.as_mut().ok_or(MISSING)
    }

    fn check_affinity(&self) -> R<()> {
        if !self.enabled {
            return Err(UNSUPPORTED);
        }
        if self
            .saved
            .as_ref()
            .is_some_and(|s| s.thread != thread::current().id())
        {
            return Err(UNSUPPORTED);
        }
        Ok(())
    }

    fn affinity(&self, process: bool) -> R<Vec<usize>> {
        self.check_affinity()?;
        if process {
            cpu_platform::process_affinity().map_err(affinity_error)
        } else {
            cpu_platform::thread_affinity().map_err(affinity_error)
        }
    }

    fn select(&mut self, mut ids: Vec<usize>) -> R<i64> {
        self.check_affinity()?;
        if ids.is_empty() || ids.len() > MAX_IDS {
            return Err(INVALID);
        }
        ids.sort_unstable();
        if ids.windows(2).any(|w| w[0] == w[1]) {
            return Err(INVALID);
        }
        let current = self.affinity(false)?;
        let allowed = self
            .saved
            .as_ref()
            .map_or(current.as_slice(), |s| s.original.as_slice());
        // Do not expand the original calling thread's allowed CPU mask.
        if ids.iter().any(|id| !allowed.contains(id)) {
            return Err(PERMISSION);
        }
        if ids == current {
            return Ok(0);
        }
        if self.saved.is_none() {
            self.saved = Some(SavedAffinity {
                thread: thread::current().id(),
                original: current.clone(),
            });
        }
        cpu_platform::set_thread_affinity(&ids).map_err(affinity_error)?;
        // Linux may silently intersect a requested mask with cgroup
        // restrictions. Verify the actual kernel mask before reporting success.
        match self.affinity(false) {
            Ok(actual) if actual == ids => Ok(0),
            _ => {
                let _ = cpu_platform::set_thread_affinity(&current);
                Err(OS)
            }
        }
    }

    fn restore(&mut self) -> R<i64> {
        self.check_affinity()?;
        let Some(saved) = self.saved.as_ref() else {
            // On unsupported platforms even a no-op restore is reported
            // unsupported rather than a false successful affinity operation.
            self.affinity(false)?;
            return Ok(0);
        };
        cpu_platform::set_thread_affinity(&saved.original).map_err(affinity_error)?;
        if cpu_platform::thread_affinity().map_err(affinity_error)? != saved.original {
            return Err(OS);
        }
        self.saved = None;
        Ok(0)
    }

    pub(crate) fn invoke(
        &mut self,
        op: i64,
        args: [i64; 4],
        bank: &mut [u8],
    ) -> Result<i64, String> {
        if !(940..=959).contains(&op) && op != 1432 {
            return Err(format!("unknown CPU service operation {op}"));
        }
        Ok(self.dispatch(op, args, bank).unwrap_or_else(|e| e))
    }

    fn dispatch(&mut self, op: i64, [a, b, c, d]: [i64; 4], bank: &mut [u8]) -> R<i64> {
        let valid = match op {
            940..=944 | 958 | 959 => [a, b, c, d] == [0; 4],
            945 | 946 | 956 => [b, c, d] == [0; 3],
            947..=949 | 953 => d == 0,
            _ => [c, d] == [0; 2],
        };
        if !valid {
            return Err(INVALID);
        }
        if (954..=958).contains(&op) && !self.enabled {
            return Err(UNSUPPORTED);
        }
        match op {
            1432 => {
                if !(1..=32).contains(&b) {
                    return Err(INVALID);
                }
                let name = std::str::from_utf8(&bank[range(bank, a, b)?]).map_err(|_| INVALID)?;
                if !name
                    .bytes()
                    .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == b'.')
                {
                    return Err(INVALID);
                }
                Ok(i64::from(feature_available(name)?))
            }
            940 => self.sample()?.refresh(),
            941 => count(self.sample()?.sys.cpus().len()),
            942 => count(
                System::physical_core_count()
                    .filter(|n| *n > 0)
                    .ok_or(MISSING)?,
            ),
            943 => count(thread::available_parallelism().map_err(|_| OS)?.get()),
            944 => {
                let s = self.sample()?;
                s.usage(s.sys.global_cpu_usage())
            }
            945 => {
                let s = self.sample()?;
                s.usage(s.core(a)?.cpu_usage())
            }
            946 => nonzero_frequency(self.sample()?.core(a)?.frequency()),
            947..=949 => {
                let core = self.sample()?.core(a)?;
                let value = match op {
                    947 => core.name(),
                    948 => core.brand(),
                    _ => core.vendor_id(),
                };
                output(bank, b, c, optional_text(value).ok_or(MISSING)?.as_bytes())
            }
            950 => output(bank, a, b, std::env::consts::ARCH.as_bytes()),
            951 => json_output(bank, a, b, json!(detected_features())),
            952 => json_output(bank, a, b, self.sample()?.snapshot_json()),
            953 => {
                let sample = self.sample()?;
                let value =
                    sample.core_json(usize::try_from(a).map_err(|_| INVALID)?, sample.core(a)?);
                json_output(bank, b, c, value)
            }
            954 | 955 => {
                let ids = self.affinity(op == 955)?;
                if ids.len() > MAX_IDS {
                    return Err(LIMIT);
                }
                let bytes: Vec<_> = ids
                    .into_iter()
                    .map(count)
                    .collect::<R<Vec<_>>>()?
                    .into_iter()
                    .flat_map(i64::to_le_bytes)
                    .collect();
                output(bank, a, b, &bytes)
            }
            956 => self.select(vec![usize::try_from(a).map_err(|_| INVALID)?]),
            957 => {
                let n = usize::try_from(b).map_err(|_| INVALID)?;
                if n == 0 || n > MAX_IDS {
                    return Err(INVALID);
                }
                let raw = &bank[range(bank, a, b.checked_mul(8).ok_or(INVALID)?)?];
                let mut ids = Vec::with_capacity(n);
                for bytes in raw.as_chunks::<8>().0 {
                    ids.push(usize::try_from(i64::from_le_bytes(*bytes)).map_err(|_| INVALID)?);
                }
                self.select(ids)
            }
            958 => self.restore(),
            959 => {
                if !self.enabled {
                    return Ok(0);
                }
                match self.affinity(false) {
                    Ok(_) => Ok(1),
                    Err(UNSUPPORTED) => Ok(0),
                    Err(e) => Err(e),
                }
            }
            _ => Err(INVALID),
        }
    }
}

impl Drop for CpuState {
    fn drop(&mut self) {
        if self
            .saved
            .as_ref()
            .is_some_and(|s| s.thread == thread::current().id())
        {
            let _ = self.restore();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn call(s: &mut CpuState, bank: &mut [u8], op: i64, args: [i64; 4]) -> i64 {
        s.invoke(op, args, bank).unwrap()
    }

    #[test]
    fn real_cpu_information_and_usage_interval() {
        let mut state = CpuState::default();
        let mut bank = vec![0u8; 256 * 1024];
        assert_eq!(call(&mut state, &mut bank, 940, [0; 4]), UNREADY);
        let logical = call(&mut state, &mut bank, 941, [0; 4]);
        assert!(logical > 0);
        let n = call(&mut state, &mut bank, 950, [0, 64, 0, 0]);
        assert_eq!(&bank[..n as usize], std::env::consts::ARCH.as_bytes());
        assert_eq!(call(&mut state, &mut bank, 944, [0; 4]), UNREADY);
        let n = call(&mut state, &mut bank, 953, [0, 0, 4096, 0]);
        let core: Value = serde_json::from_slice(&bank[..n as usize]).unwrap();
        assert_eq!(core["sample_index"], 0);
        assert!(core["usage_basis_points"].is_null());
        let n = call(&mut state, &mut bank, 951, [0, 4096, 0, 0]);
        let feature: Value = serde_json::from_slice(&bank[..n as usize]).unwrap();
        assert!(feature.is_array());
        thread::sleep(MINIMUM_CPU_UPDATE_INTERVAL + std::time::Duration::from_millis(40));
        assert_eq!(call(&mut state, &mut bank, 940, [0; 4]), 0);
        assert!((0..=10000).contains(&call(&mut state, &mut bank, 944, [0; 4])));
        assert!((0..=10000).contains(&call(&mut state, &mut bank, 945, [0, 0, 0, 0])));
        let capacity = bank.len() as i64;
        let n = call(&mut state, &mut bank, 952, [0, capacity, 0, 0]);
        let snapshot: Value = serde_json::from_slice(&bank[..n as usize]).unwrap();
        assert_eq!(snapshot["logical_count"], logical);
        assert_eq!(snapshot["cpus"].as_array().unwrap().len(), logical as usize);
        assert_eq!(
            call(&mut state, &mut bank, 945, [logical, 0, 0, 0]),
            INVALID
        );
        assert_eq!(call(&mut state, &mut bank, 950, [0, 1, 0, 0]), CAPACITY);
        assert_eq!(call(&mut state, &mut bank, 950, [-1, 1, 0, 0]), INVALID);
    }

    #[test]
    fn affinity_select_restore_and_stale_host_control() {
        // Only the dedicated test thread can be pinned, not the test runner
        // or unrelated processes/threads.
        thread::spawn(|| {
            let mut state = CpuState::default();
            let mut bank = vec![0; 8192];
            let supported = call(&mut state, &mut bank, 959, [0; 4]);
            eprintln!("CPU affinity support: {supported}");
            if supported == 0 {
                assert_eq!(call(&mut state, &mut bank, 956, [0; 4]), UNSUPPORTED);
                return;
            }
            assert_eq!(supported, 1);
            let original = cpu_platform::thread_affinity().unwrap();
            let process = cpu_platform::process_affinity().unwrap();
            let n = call(&mut state, &mut bank, 954, [0, 8192, 0, 0]);
            assert_eq!(n, (original.len() * 8) as i64);
            assert_eq!(call(&mut state, &mut bank, 956, [-1, 0, 0, 0]), INVALID);
            assert_eq!(
                call(&mut state, &mut bank, 956, [(MAX_IDS + 1) as i64, 0, 0, 0]),
                PERMISSION
            );
            let first = original[0];
            eprintln!(
                "Original calling-thread affinity: {} CPUs; selecting CPU {first}",
                original.len()
            );
            assert_eq!(call(&mut state, &mut bank, 956, [first as i64, 0, 0, 0]), 0);
            assert_eq!(cpu_platform::thread_affinity().unwrap(), vec![first]);
            eprintln!("Verified selected affinity: [{first}]");
            assert_eq!(cpu_platform::process_affinity().unwrap(), process);
            assert_eq!(call(&mut state, &mut bank, 958, [0; 4]), 0);
            assert_eq!(cpu_platform::thread_affinity().unwrap(), original);
            eprintln!("Verified restoration: {} CPUs", original.len());
            let bytes: Vec<_> = original
                .iter()
                .flat_map(|n| (*n as i64).to_le_bytes())
                .collect();
            bank[..bytes.len()].copy_from_slice(&bytes);
            assert_eq!(
                call(&mut state, &mut bank, 957, [0, original.len() as i64, 0, 0]),
                0
            );
            assert_eq!(call(&mut state, &mut bank, 956, [first as i64, 0, 0, 0]), 0);
            drop(state);
            assert_eq!(cpu_platform::thread_affinity().unwrap(), original);
            eprintln!("Verified restoration: {} CPUs", original.len());
        })
        .join()
        .unwrap();
        let mut state = CpuState::default();
        let mut bank = [0; 64];
        state.disable_affinity();
        assert_eq!(call(&mut state, &mut bank, 959, [0; 4]), 0);
        for op in 954..=958 {
            assert_eq!(
                call(&mut state, &mut bank, op, [0; 4]),
                UNSUPPORTED,
                "op {op}"
            );
        }
        assert!(call(&mut state, &mut bank, 950, [0, 64, 0, 0]) > 0);
    }
}
