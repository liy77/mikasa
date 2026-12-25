//! Shared host process/module service. Guest ABI contains only bounded bank
//! offsets and opaque runtime/capture/module/value IDs, never host pointers.
use super::__mikasa_host_process;
include!("../../../../std/js_host.rs");

#[derive(Default)]
pub(super) struct JsState {
    registry: __mikasa_js_host::State,
}

fn range(bank: &[u8], at: i64, n: i64) -> Result<std::ops::Range<usize>, i64> {
    let at = usize::try_from(at).map_err(|_| -1)?;
    let n = usize::try_from(n).map_err(|_| -1)?;
    let end = at
        .checked_add(n)
        .filter(|end| *end <= bank.len())
        .ok_or(-1)?;
    Ok(at..end)
}
fn text(bank: &[u8], at: i64, n: i64, limit: usize) -> Result<&str, i64> {
    if n < 0 || n as u64 > limit as u64 {
        return Err(-9);
    }
    std::str::from_utf8(&bank[range(bank, at, n)?]).map_err(|_| -10)
}
fn descriptor<const N: usize>(bank: &[u8], at: i64) -> Result<[i64; N], i64> {
    let data = &bank[range(bank, at, (8 * N) as i64)?];
    Ok(std::array::from_fn(|i| {
        i64::from_le_bytes(data[i * 8..i * 8 + 8].try_into().expect("descriptor field"))
    }))
}
fn output(bank: &mut [u8], at: i64, cap: i64, data: &[u8]) -> Result<i64, i64> {
    if cap == 0 {
        return Ok(data.len() as i64);
    }
    let dst = range(bank, at, cap)?;
    if dst.len() < data.len() {
        return Err(-6);
    }
    bank[dst.start..dst.start + data.len()].copy_from_slice(data);
    Ok(data.len() as i64)
}
impl JsState {
    pub(super) fn invoke(
        &mut self,
        op: i64,
        args: [i64; 4],
        bank: &mut [u8],
    ) -> Result<i64, String> {
        if !(1060..=1070).contains(&op) {
            return Err("JS: unknown service opcode".into());
        }
        Ok(self.dispatch(op, args, bank).unwrap_or_else(|code| code))
    }
    fn dispatch(&mut self, op: i64, [a, b, c, d]: [i64; 4], bank: &mut [u8]) -> Result<i64, i64> {
        match op {
            1060 => Ok(self.registry.runtime(text(bank, a, b, 4096)?, c)),
            1061 => Ok(i64::from(self.registry.valid_runtime(a))),
            1062 => {
                let [script, n, arg, m, input, k] = descriptor::<6>(bank, b)?;
                let script = text(bank, script, n, 32768)?;
                let arg = text(bank, arg, m, 32768)?;
                if !(0..=65536).contains(&k) {
                    return Err(-9);
                }
                let input = &bank[range(bank, input, k)?];
                Ok(self.registry.run(a, c, script, arg, input, d))
            }
            1063 => Ok(self.registry.capture_info(a, b)),
            1064 => {
                let [at, max] = descriptor::<2>(bank, d)?;
                let data = self.registry.capture_bytes(a, b, c, max)?;
                output(bank, at, max, &data)
            }
            1065 => Ok(self.registry.close(a, b)),
            1066 => Ok(self.registry.load(a, text(bank, b, c, 4096)?, d)),
            1067 => Ok(self.registry.module_info(a, b)),
            1068 => {
                let [name, n, json, m, expected] = descriptor::<5>(bank, b)?;
                Ok(self.registry.request(
                    a,
                    c,
                    text(bank, name, n, 4096)?,
                    text(bank, json, m, 65536)?,
                    d,
                    expected,
                ))
            }
            1069 => Ok(self.registry.value_info(a, b)),
            1070 => output(bank, c, d, self.registry.text(a, b)?.as_bytes()),
            _ => Err(-1),
        }
    }
}
