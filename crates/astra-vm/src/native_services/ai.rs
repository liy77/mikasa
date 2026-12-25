#[path = "../../../../std/native_ai_core.rs"]
mod core;
pub(crate) type AiState = core::AiRegistry;

fn range(bank: &[u8], offset: i64, length: i64) -> Result<std::ops::Range<usize>, String> {
    let offset = usize::try_from(offset).map_err(|_| "AI: invalid offset")?;
    let length = usize::try_from(length).map_err(|_| "AI: invalid length")?;
    let end = offset
        .checked_add(length)
        .filter(|end| *end <= bank.len())
        .ok_or("AI: invalid range")?;
    Ok(offset..end)
}
fn input(bank: &[u8], offset: i64, length: i64) -> Result<&str, String> {
    std::str::from_utf8(&bank[range(bank, offset, length)?]).map_err(|_| "AI: invalid UTF-8".into())
}
fn output(bank: &mut [u8], offset: i64, capacity: i64, value: &str) -> Result<i64, String> {
    let r = range(bank, offset, capacity)?;
    if value.len() > r.len() {
        return Err("AI: insufficient output capacity".into());
    }
    bank[r.start..r.start + value.len()].copy_from_slice(value.as_bytes());
    Ok(value.len() as i64)
}
impl core::AiRegistry {
    pub(super) fn invoke(&mut self, op: i64, a: [i64; 4], bank: &mut [u8]) -> Result<i64, String> {
        let result = (|| match op {
            1110 => self.create(input(bank, a[0], a[1])?, input(bank, a[2], a[3])?),
            1111 => self.configure(a[0], a[1], input(bank, a[2], a[3])?),
            1112 => self.number(a[0], a[1], a[2]),
            1113 => self.request(a[0], a[1], input(bank, a[2], a[3])?),
            1114 => self.meta(a[0], a[1]),
            1115 => {
                let value = self.field(a[0], a[1])?;
                output(bank, a[2], a[3], &value)
            }
            1116 => {
                // Reject undersized buffers before consuming an SSE event.
                let r = range(bank, a[2], a[3])?;
                if r.len() < 32 * 1024 || !matches!(a[1], 0 | 1) {
                    return Err("AI: invalid event capacity or mode".into());
                }
                let value = self.next(a[0], a[1] == 1)?;
                output(bank, a[2], a[3], &value)
            }
            1117 => self.close(a[0]),
            _ => Err("AI: unknown operation".into()),
        })();
        Ok(result.unwrap_or(-1))
    }
}
