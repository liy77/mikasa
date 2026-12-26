//! Safe dispatch around the trusted C registry. No guest values are host pointers.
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

impl CState {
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
}
