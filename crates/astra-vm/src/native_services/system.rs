use std::{
    path::PathBuf,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const INVALID: i64 = -1;
const OS_ERROR: i64 = -5;
const CAPACITY: i64 = -6;
const LIMIT: i64 = -9;
const ENCODING: i64 = -10;
const MAX_SLEEP_NS: i64 = 60_000_000_000;
const MAX_SLEEP_MS: i64 = 60_000;

pub(crate) struct SystemState {
    origin: Instant,
    advanced: Option<super::system_advanced::HostInfo>,
}

impl Default for SystemState {
    fn default() -> Self {
        Self {
            origin: Instant::now(),
            advanced: None,
        }
    }
}

fn wall_elapsed() -> Result<Duration, i64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| LIMIT)
}

fn count(d: Duration, millis: bool) -> Result<i64, i64> {
    i64::try_from(if millis { d.as_millis() } else { d.as_nanos() }).map_err(|_| LIMIT)
}

pub(super) fn output(bank: &mut [u8], off: i64, cap: i64, bytes: &[u8]) -> Result<i64, i64> {
    let off = usize::try_from(off).map_err(|_| INVALID)?;
    let cap = usize::try_from(cap).map_err(|_| INVALID)?;
    let end = off.checked_add(cap).ok_or(INVALID)?;
    if end > bank.len() {
        return Err(INVALID);
    }
    if bytes.len() > cap {
        return Err(CAPACITY);
    }
    let count = i64::try_from(bytes.len()).map_err(|_| LIMIT)?;
    bank[off..off + bytes.len()].copy_from_slice(bytes);
    Ok(count)
}

fn path(bank: &mut [u8], off: i64, cap: i64, p: PathBuf) -> Result<i64, i64> {
    let text = p.as_os_str().to_str().ok_or(ENCODING)?;
    output(bank, off, cap, text.as_bytes())
}

impl SystemState {
    pub(crate) fn invoke(
        &mut self,
        op: i64,
        args: [i64; 4],
        bank: &mut [u8],
    ) -> Result<i64, String> {
        if matches!(op, 1435 | 1436) {
            return Ok(crate::system_permissions::invoke(op == 1436, args));
        }
        if op == 1433 {
            if args[2..] != [0, 0] || args[1] <= 0 || output(bank, args[0], args[1], &[]).is_err() {
                return Ok(INVALID);
            }
            return Ok(crate::system_gallery::pick()
                .and_then(|path| output(bank, args[0], args[1], path.as_bytes()))
                .unwrap_or_else(|status| status));
        }
        if op == 1434 {
            return Ok(if args == [0; 4] {
                crate::system_gallery::available() as i64
            } else {
                INVALID
            });
        }
        if op == 1430 || op == 1431 {
            let result = match op {
                1430 if args[2..] == [0, 0] => {
                    crate::system_platform::process_usage().and_then(|values| {
                        let mut bytes = [0u8; 72];
                        for (chunk, value) in bytes.as_chunks_mut::<8>().0.iter_mut().zip(values) {
                            chunk.copy_from_slice(&value.to_le_bytes());
                        }
                        output(bank, args[0], args[1], &bytes)
                    })
                }
                1431 => (|| {
                    let start = usize::try_from(args[0]).map_err(|_| INVALID)?;
                    let size = usize::try_from(args[1]).map_err(|_| INVALID)?;
                    if size > 4096 {
                        return Err(INVALID);
                    }
                    let end = start
                        .checked_add(size)
                        .filter(|&end| end <= bank.len())
                        .ok_or(INVALID)?;
                    let path = std::str::from_utf8(&bank[start..end]).map_err(|_| ENCODING)?;
                    let values = crate::system_platform::filesystem_usage(path)?;
                    let mut bytes = [0u8; 48];
                    for (chunk, value) in bytes.as_chunks_mut::<8>().0.iter_mut().zip(values) {
                        chunk.copy_from_slice(&value.to_le_bytes());
                    }
                    output(bank, args[2], args[3], &bytes)
                })(),
                _ => Err(INVALID),
            };
            return Ok(result.unwrap_or_else(|code| code));
        }
        if (1400..=1429).contains(&op) {
            let result = if matches!(op, 1407 | 1408 | 1428 | 1429) {
                if args[2..] != [0, 0] {
                    Err(INVALID)
                } else {
                    crate::system_platform::text(op)
                        .and_then(|bytes| output(bank, args[0], args[1], &bytes))
                }
            } else if args != [0; 4] {
                Err(INVALID)
            } else {
                crate::system_platform::scalar(op)
            };
            return Ok(result.unwrap_or_else(|code| code));
        }
        if (713..=735).contains(&op) {
            return Ok(self
                .advanced
                .get_or_insert_with(Default::default)
                .invoke(op, args, bank)
                .unwrap_or_else(|code| code));
        }
        if !(700..=712).contains(&op) {
            return Err(format!("unknown native system operation {op}"));
        }
        Ok(self.dispatch(op, args, bank).unwrap_or_else(|code| code))
    }

    fn dispatch(&self, op: i64, [a, b, c, d]: [i64; 4], bank: &mut [u8]) -> Result<i64, i64> {
        // Reserved arguments must be zero to keep the gateway versionable.
        if match op {
            700..=703 | 706..=707 => [a, b, c, d] != [0; 4],
            704..=705 => [b, c, d] != [0; 3],
            708..=712 => [c, d] != [0; 2],
            _ => true,
        } {
            return Err(INVALID);
        }
        match op {
            700 => count(wall_elapsed()?, false),
            701 => count(wall_elapsed()?, true),
            702 => count(self.origin.elapsed(), false),
            703 => count(self.origin.elapsed(), true),
            704 => {
                if !(0..=MAX_SLEEP_NS).contains(&a) {
                    return Err(INVALID);
                }
                thread::sleep(Duration::from_nanos(a as u64));
                Ok(0)
            }
            705 => {
                if !(0..=MAX_SLEEP_MS).contains(&a) {
                    return Err(INVALID);
                }
                thread::sleep(Duration::from_millis(a as u64));
                Ok(0)
            }
            706 => Ok(i64::from(std::process::id())),
            707 => i64::try_from(thread::available_parallelism().map_err(|_| OS_ERROR)?.get())
                .map_err(|_| LIMIT),
            708 => path(bank, a, b, std::env::current_dir().map_err(|_| OS_ERROR)?),
            709 => path(bank, a, b, std::env::temp_dir()),
            710 => path(bank, a, b, std::env::current_exe().map_err(|_| OS_ERROR)?),
            711 => output(bank, a, b, std::env::consts::OS.as_bytes()),
            712 => output(bank, a, b, std::env::consts::ARCH.as_bytes()),
            _ => Err(INVALID),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(s: &mut SystemState, op: i64, args: [i64; 4], bank: &mut [u8]) -> i64 {
        s.invoke(op, args, bank).unwrap()
    }

    #[test]
    fn image_picker_validates_output_before_showing_any_ui() {
        let mut state = SystemState::default();
        let mut bank = [0x55; 16];
        for args in [[-1, 1, 0, 0], [0, 0, 0, 0], [15, 2, 0, 0], [0, 16, 1, 0]] {
            assert_eq!(call(&mut state, 1433, args, &mut bank), INVALID);
        }
        assert_eq!(call(&mut state, 1434, [0, 1, 0, 0], &mut bank), INVALID);
        assert!(matches!(call(&mut state, 1434, [0; 4], &mut bank), 0 | 1));
        assert_eq!(bank, [0x55; 16]);
    }

    #[test]
    fn platform_abi_rejects_reserved_arguments_and_never_writes_on_error() {
        let mut s = SystemState::default();
        let mut bank = [0x55; 16];
        assert_eq!(call(&mut s, 1400, [1, 0, 0, 0], &mut bank), INVALID);
        assert_eq!(call(&mut s, 1407, [0, 16, 1, 0], &mut bank), INVALID);
        assert_eq!(call(&mut s, 1408, [0, 16, 0, 1], &mut bank), INVALID);
        assert_eq!(bank, [0x55; 16]);
        if !cfg!(target_os = "macos") {
            assert_eq!(call(&mut s, 1407, [0, 16, 0, 0], &mut bank), -11);
            assert_eq!(bank, [0x55; 16]);
        }
        if !cfg!(target_os = "ios") {
            assert_eq!(call(&mut s, 1408, [0, 16, 0, 0], &mut bank), -11);
            assert_eq!(bank, [0x55; 16]);
        }
    }

    #[test]
    fn resource_snapshots_have_exact_sizes_and_do_not_write_on_failure() {
        let mut state = SystemState::default();
        let mut bank = [0x55; 128];
        let failed = call(&mut state, 1430, [0, 71, 0, 0], &mut bank);
        assert!(failed < 0);
        assert_eq!(bank, [0x55; 128]);
        assert_eq!(call(&mut state, 1430, [0, 72, 1, 0], &mut bank), INVALID);
        assert_eq!(bank, [0x55; 128]);
        bank[..3].copy_from_slice(b"bad");
        let before = bank;
        assert!(call(&mut state, 1431, [0, 3, 8, 48], &mut bank) < 0);
        assert_eq!(bank, before);
        #[cfg(any(
            target_os = "linux",
            target_os = "android",
            target_os = "macos",
            target_os = "ios"
        ))]
        {
            assert_eq!(call(&mut state, 1430, [8, 72, 0, 0], &mut bank), 72);
            let expected = crate::system_platform::process_usage().unwrap();
            let actual = |bank: &[u8], index: usize| {
                i64::from_le_bytes(bank[8 + index * 8..16 + index * 8].try_into().unwrap())
            };
            assert!(actual(&bank, 0) <= expected[0] && actual(&bank, 1) <= expected[1]);
            assert!(actual(&bank, 2) > 0 && actual(&bank, 2) <= expected[2]);
            bank[0] = b'/';
            assert_eq!(call(&mut state, 1431, [0, 1, 8, 48], &mut bank), 48);
            let expected = crate::system_platform::filesystem_usage("/").unwrap();
            assert_eq!(actual(&bank, 0), expected[0]);
            assert_eq!(actual(&bank, 1), expected[1]);
        }
    }

    #[test]
    fn wall_matches_host_and_sleep_uses_monotonic_clock() {
        let mut s = SystemState::default();
        let mut bank = [0; 1];
        let host = wall_elapsed().unwrap().as_nanos() as i64;
        let ns = call(&mut s, 700, [0; 4], &mut bank);
        assert!(ns >= host && ns - host < 5_000_000_000);
        let ms = call(&mut s, 701, [0; 4], &mut bank);
        assert!(ms >= ns / 1_000_000 && ms - ns / 1_000_000 < 5000);
        let before = call(&mut s, 702, [0; 4], &mut bank);
        assert_eq!(call(&mut s, 704, [10_000_000, 0, 0, 0], &mut bank), 0);
        assert_eq!(call(&mut s, 705, [30, 0, 0, 0], &mut bank), 0);
        let after = call(&mut s, 702, [0; 4], &mut bank);
        assert!(after - before >= 40_000_000);
        assert!(call(&mut s, 703, [0; 4], &mut bank) >= after / 1_000_000);
        let mut fresh = SystemState::default();
        assert!(call(&mut fresh, 702, [0; 4], &mut bank) < after);
    }

    #[test]
    fn actual_host_system_values_and_paths() {
        let mut s = SystemState::default();
        let mut bank = vec![0xA5; 32768];
        assert_eq!(
            call(&mut s, 706, [0; 4], &mut bank),
            i64::from(std::process::id())
        );
        assert_eq!(
            call(&mut s, 707, [0; 4], &mut bank),
            thread::available_parallelism().unwrap().get() as i64
        );
        let expected = [
            (
                708,
                std::env::current_dir()
                    .unwrap()
                    .into_os_string()
                    .into_string()
                    .unwrap(),
            ),
            (
                709,
                std::env::temp_dir().into_os_string().into_string().unwrap(),
            ),
            (
                710,
                std::env::current_exe()
                    .unwrap()
                    .into_os_string()
                    .into_string()
                    .unwrap(),
            ),
            (711, std::env::consts::OS.to_owned()),
            (712, std::env::consts::ARCH.to_owned()),
        ];
        for (op, text) in expected {
            bank.fill(0xA5);
            let n = call(&mut s, op, [5, 32763, 0, 0], &mut bank);
            assert_eq!(n, text.len() as i64);
            assert_eq!(&bank[5..5 + n as usize], text.as_bytes());
            assert_eq!(bank[4], 0xA5);
            assert_eq!(bank[5 + n as usize], 0xA5);
            let snapshot = bank.clone();
            assert_eq!(call(&mut s, op, [5, n - 1, 0, 0], &mut bank), CAPACITY);
            assert_eq!(bank, snapshot);
        }
    }

    #[test]
    fn rejects_invalid_ranges_durations_and_reserved_arguments() {
        let mut s = SystemState::default();
        let mut bank = [0; 16];
        for args in [
            [-1, 1, 0, 0],
            [0, -1, 0, 0],
            [i64::MAX, i64::MAX, 0, 0],
            [17, 0, 0, 0],
            [1, 16, 0, 0],
            [0, 16, 1, 0],
        ] {
            assert_eq!(call(&mut s, 711, args, &mut bank), INVALID);
        }
        assert_eq!(call(&mut s, 700, [1, 0, 0, 0], &mut bank), INVALID);
        assert_eq!(call(&mut s, 704, [-1, 0, 0, 0], &mut bank), INVALID);
        assert_eq!(
            call(&mut s, 704, [MAX_SLEEP_NS + 1, 0, 0, 0], &mut bank),
            INVALID
        );
        assert_eq!(
            call(&mut s, 705, [MAX_SLEEP_MS + 1, 0, 0, 0], &mut bank),
            INVALID
        );
        assert_eq!(call(&mut s, 705, [0, 0, 0, 0], &mut bank), 0);
        assert!(s.invoke(749, [0; 4], &mut bank).is_err());
        assert_eq!(count(Duration::MAX, false), Err(LIMIT));
        assert_eq!(count(Duration::MAX, true), Err(LIMIT));
    }

    #[cfg(unix)]
    #[test]
    fn strict_utf8_paths() {
        use std::os::unix::ffi::OsStringExt;
        let p = PathBuf::from(std::ffi::OsString::from_vec(vec![0xFF]));
        assert_eq!(path(&mut [0; 32], 0, 32, p), Err(ENCODING));
    }
}
