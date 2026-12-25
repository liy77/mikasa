use super::__mikasa_host_process;
include!("../../../../std/browser_host.rs");
pub(crate) type BrowserState = __mikasa_browser_host::State;
fn range(bank: &[u8], off: i64, len: i64) -> Result<std::ops::Range<usize>, i64> {
    let off = usize::try_from(off).map_err(|_| -1)?;
    let len = usize::try_from(len).map_err(|_| -1)?;
    let end = off
        .checked_add(len)
        .filter(|&x| x <= bank.len())
        .ok_or(-1)?;
    Ok(off..end)
}
fn string(bank: &[u8], off: i64, len: i64) -> Result<&str, i64> {
    std::str::from_utf8(&bank[range(bank, off, len)?]).map_err(|_| -1)
}
impl BrowserState {
    pub(super) fn invoke(&mut self, op: i64, a: [i64; 4], bank: &mut [u8]) -> Result<i64, String> {
        let result = (|| {
            Ok(match op {
                1180 => self.launch(string(bank, a[0], a[1])?, a[2] != 0, a[3]),
                1181 => self.new_page(a[0], a[1]),
                1182 => self.locator(a[0], string(bank, a[1], a[2])?),
                1183 => self.info(a[0], a[1], a[2]),
                1184 | 1185 => {
                    let bytes = &bank[range(bank, a[2], 32)?];
                    let mut w = [0i64; 4];
                    for (v, b) in w.iter_mut().zip(bytes.chunks_exact(8)) {
                        *v = i64::from_le_bytes(b.try_into().map_err(|_| -1)?);
                    }
                    let x = string(bank, w[0], w[1])?;
                    let y = string(bank, w[2], w[3])?;
                    if op == 1184 {
                        self.action(a[0], a[1], x, y, a[3])
                    } else {
                        self.value(a[0], a[1], x, y, a[3])
                    }
                }
                1186 => {
                    let s = self.text(a[0], a[1]).map_err(|(c, _)| c)?;
                    if a[3] == 0 {
                        s.len() as i64
                    } else {
                        let r = range(bank, a[2], a[3])?;
                        if s.len() > r.len() {
                            return Err(-9);
                        }
                        bank[r.start..r.start + s.len()].copy_from_slice(s.as_bytes());
                        s.len() as i64
                    }
                }
                1187 => self.close(a[0], a[1], a[2]),
                _ => return Err(-1),
            })
        })();
        Ok(result.unwrap_or_else(|c: i64| c))
    }
}
