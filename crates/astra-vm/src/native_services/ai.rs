//! Operations 1110 to 1117: `@ai` for the VM, the JIT and hosted AOT. The requests themselves are
//! made by the `mikasa-ai` crate.
pub(super) type AiState = mikasa_ai::Handles;

fn range(bank: &[u8], offset: i64, length: i64) -> Result<std::ops::Range<usize>, String> {
    let place = usize::try_from(offset)
        .ok()
        .zip(usize::try_from(length).ok());
    place
        .and_then(|(at, n)| Some(at..at.checked_add(n)?))
        .filter(|r| r.end <= bank.len())
        .ok_or_else(|| "AI: invalid range".into())
}

pub(super) fn input(bank: &[u8], offset: i64, length: i64) -> Option<String> {
    let r = range(bank, offset, length).ok()?;
    std::str::from_utf8(&bank[r]).ok().map(str::to_owned)
}

pub(super) fn invoke(all: &AiState, op: i64, a: [i64; 4], bank: &mut [u8]) -> Result<i64, String> {
    let text = |bank: &[u8], offset: i64, length: i64| {
        let r = range(bank, offset, length)?;
        Ok::<_, String>(String::from_utf8(bank[r].to_vec()).ok())
    };
    Ok(match op {
        1110 => match (text(bank, a[0], a[1])?, text(bank, a[2], a[3])?) {
            (Some(base), Some(model)) => all.create(&base, &model),
            _ => -1,
        },
        1111 => text(bank, a[2], a[3])?.map_or(-1, |value| all.text(a[0], a[1], &value)),
        1112 => all.number(a[0], a[1], a[2], a[3]),
        1113 => text(bank, a[2], a[3])?.map_or(-1, |input| all.request(a[0], a[1], &input)),
        1114 => all.meta(a[0], a[1]),
        // Without room it tells how much is needed.
        1115 => match all.field(a[0], a[1]) {
            None => -1,
            Some(value) if a[3] == 0 => value.len() as i64,
            Some(value) => {
                let r = range(bank, a[2], a[3])?;
                if value.len() > r.len() {
                    return Ok(-1);
                }
                bank[r.start..r.start + value.len()].copy_from_slice(value.as_bytes());
                value.len() as i64
            }
        },
        1116 => all.next(a[0], a[1], a[2]),
        1117 => all.close(a[0]),
        _ => return Err("AI: unknown operation".into()),
    })
}
