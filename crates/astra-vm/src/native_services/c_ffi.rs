//! Safe dispatch around the trusted C registry. Guest addresses only reach memory through it.
use crate::native_c_runtime::CRegistry;

#[derive(Default)]
pub(super) struct CState {
    registry: CRegistry,
}

fn text(bank: &[u8], offset: i64, length: i64, maximum: usize) -> Result<&str, String> {
    let start = usize::try_from(offset).map_err(|_| "C: negative text offset")?;
    let len = usize::try_from(length).map_err(|_| "C: negative text length")?;
    if len > maximum {
        return Err("C: text exceeds limit".into());
    }
    let end = start
        .checked_add(len)
        .filter(|&end| end <= bank.len())
        .ok_or("C: text outside byte bank")?;
    std::str::from_utf8(&bank[start..end]).map_err(|_| "C: text is not UTF-8".into())
}

/// Same order as `__mika_c_lane` in std/native_c.mika.
const LANES: [&str; 13] = [
    "bool", "i8", "u8", "i16", "u16", "i32", "u32", "i64", "u64", "f32", "f64", "ptr", "char",
];
fn lane(code: i64) -> Result<&'static str, String> {
    usize::try_from(code)
        .ok()
        .and_then(|n| LANES.get(n).copied())
        .ok_or_else(|| "C: unknown memory type".into())
}

impl CState {
    pub(super) fn take(
        &mut self,
        op: i64,
        [a, b, c, d]: [i64; 4],
    ) -> Option<Box<dyn FnOnce() -> Result<i64, String> + Send>> {
        self.registry
            .take_general(a, (op - 1466) as usize, [b, c, d])
    }

    pub(super) fn invoke(
        &mut self,
        op: i64,
        [a, b, c, d]: [i64; 4],
        bank: &mut [u8],
    ) -> Result<i64, String> {
        match op {
            1040 => match (c, d) {
                (0, 0) => self.registry.open_trusted(text(bank, a, b, 4096)?),
                (1, 0) => self.registry.open_linked(text(bank, a, b, 4096)?),
                (2, 0) => self.registry.open_verified_linked(text(bank, a, b, 4096)?),
                _ => Err("C: invalid library open mode".into()),
            },
            1041 => {
                self.registry.close_library(a)?;
                Ok(0)
            }
            1042 => {
                let symbol = text(bank, b, c, 255)?;
                if (16..32).contains(&d) {
                    self.registry.bind_linked(a, symbol, d - 16)
                } else {
                    self.registry.bind(a, symbol, d)
                }
            }
            1043 => {
                self.registry.close_function(a)?;
                Ok(0)
            }
            1044..=1059 => self.registry.call(a, op - 1044, [b, c, d]),
            1450..=1453 => self.registry.call(a, op - 1450 + 32, [b, c, d]),
            1454 => match (c, d) {
                (0, 0) => self.registry.open_system(text(bank, a, b, 64)?),
                _ => Err("C: invalid library open mode".into()),
            },
            // The text is `symbol|signature`; only `|signature` binds the address in `a`.
            1455 => {
                let (symbol, signature) = text(bank, b, c, 1024)?
                    .split_once('|')
                    .ok_or("C: malformed binding")?;
                let (symbol, signature) = (symbol.to_owned(), signature.to_owned());
                match d {
                    0 | 1 => self.registry.bind_signature(a, &symbol, &signature, d == 1),
                    2 if symbol.is_empty() => self.registry.bind_address(a, &signature),
                    _ => Err("C: invalid binding mode".into()),
                }
            }
            1456 => {
                self.registry.push(a, [b, c, d])?;
                Ok(0)
            }
            1458 => self.registry.symbol(a, text(bank, b, c, 255)?),
            1459 => match b {
                0 => self.registry.alloc(a),
                1 => self.registry.free(a).map(|()| 0),
                _ => Err("C: unknown memory operation".into()),
            },
            1460 => self.registry.read(a, lane(b)?, c != 0),
            1461 => {
                self.registry.write(a, lane(b)?, c, d != 0)?;
                Ok(0)
            }
            // Bit 0 trusts the address, bit 1 is UTF-16.
            1462 => {
                let value = text(bank, b, c, 1 << 22)?;
                self.registry.write_text(a, value, d & 2 != 0, d & 1 != 0)
            }
            // The text of at most `d >> 2` units, for a buffer of `c` bytes.
            1463 => {
                let value = self.registry.read_text(a, d >> 2, d & 2 != 0, d & 1 != 0)?;
                let start = usize::try_from(b).map_err(|_| "C: negative text offset")?;
                let room = usize::try_from(c).map_err(|_| "C: negative text length")?;
                if value.len() > room {
                    return Err("C: text does not fit its buffer".into());
                }
                bank.get_mut(start..start.saturating_add(value.len()))
                    .ok_or("C: text outside byte bank")?
                    .copy_from_slice(value.as_bytes());
                Ok(value.len() as i64)
            }
            1464 => self.registry.callback(a, b, c),
            1465 => match b {
                0 => self.registry.callback_address(a),
                1 => self.registry.callback_waiting(a),
                2 => self.registry.callback_calls(a),
                3 => self.registry.callback_argument(a, c),
                4 => self.registry.callback_next(a).map(|()| 0),
                5 => self.registry.callback_close(a).map(|()| 0),
                _ => Err("C: unknown callback operation".into()),
            },
            1466..=1469 => self
                .registry
                .invoke_general(a, (op - 1466) as usize, [b, c, d]),
            _ => Err("C: unknown service operation".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bank_bounds_and_invalid_handles_fail_before_ffi() {
        let mut state = CState::default();
        let mut bank = [0u8; 64];
        for args in [
            [-1, 1, 0, 0],
            [0, -1, 0, 0],
            [60, 5, 0, 0],
            [0, 4097, 0, 0],
            [0, 0, 0, 0],
        ] {
            assert!(state.invoke(1040, args, &mut bank).is_err());
        }
        bank[..3].copy_from_slice(b"foo");
        assert!(state.invoke(1040, [0, 3, 0, 0], &mut bank).is_err());
        assert!(state.invoke(1042, [1, 0, 3, 99], &mut bank).is_err());
        assert!(state.invoke(1044, [1, 0, 0, 0], &mut bank).is_err());
        assert!(state.invoke(1041, [1, 0, 0, 0], &mut bank).is_err());
        assert!(state.invoke(1043, [1, 0, 0, 0], &mut bank).is_err());
    }

    #[test]
    fn memory_checks_its_bounds_and_its_owner() {
        let mut state = CState::default();
        let mut bank = [0u8; 64];
        let at = state.invoke(1459, [8, 0, 0, 0], &mut bank).unwrap();
        let i32_lane = 5;
        assert_eq!(
            state.invoke(1461, [at + 4, i32_lane, -7, 0], &mut bank),
            Ok(0)
        );
        assert_eq!(
            state.invoke(1460, [at + 4, i32_lane, 0, 0], &mut bank),
            Ok(-7)
        );
        assert_eq!(state.invoke(1460, [at, i32_lane, 0, 0], &mut bank), Ok(0));
        // Past the end, also with a trusted pointer; out of any block; null.
        for (address, trusted) in [(at + 5, 0), (at + 5, 1), (at - 1, 0), (0, 1), (16, 0)] {
            assert!(state
                .invoke(1460, [address, i32_lane, trusted, 0], &mut bank)
                .is_err());
        }
        assert!(state
            .invoke(1461, [at, i32_lane, 1 << 40, 0], &mut bank)
            .is_err());
        bank[..8].copy_from_slice(b"12345678");
        assert!(
            state.invoke(1462, [at, 0, 8, 0], &mut bank).is_err(),
            "no room for the zero"
        );
        assert_eq!(state.invoke(1462, [at, 0, 7, 0], &mut bank), Ok(7));
        assert_eq!(state.invoke(1463, [at, 32, 32, 7 << 2], &mut bank), Ok(7));
        assert_eq!(&bank[32..39], b"1234567");
        assert_eq!(state.invoke(1459, [at, 1, 0, 0], &mut bank), Ok(0));
        assert!(state.invoke(1459, [at, 1, 0, 0], &mut bank).is_err());
        assert!(state.invoke(1460, [at, i32_lane, 0, 0], &mut bank).is_err());
    }

    #[test]
    fn a_closed_callback_answers_nothing() {
        let mut state = CState::default();
        let mut bank = [0u8; 8];
        let id = state.invoke(1464, [5, 1, 9, 0], &mut bank).unwrap();
        let at = state.invoke(1465, [id, 0, 0, 0], &mut bank).unwrap();
        // SAFETY: the address is a callback of this registry.
        let call: extern "C" fn(i64, i64, i64, i64) -> i64 =
            crate::native_c_runtime::callback_at(at);
        assert_eq!([call(1, 2, 3, 4), call(5, 6, 7, 8)], [5, 9]);
        assert_eq!(state.invoke(1465, [id, 3, 3, 0], &mut bank), Ok(4));
        assert!(state.invoke(1465, [id, 3, 4, 0], &mut bank).is_err());
        state.invoke(1465, [id, 5, 0, 0], &mut bank).unwrap();
        assert_eq!(call(1, 2, 3, 4), 0);
        assert!(state.invoke(1465, [id, 0, 0, 0], &mut bank).is_err());
    }
}
