//! Byte-bank adapter for the shared native Mocida UIKit implementation.
#[allow(dead_code)]
#[path = "../../../../std/native_uikit.rs"]
mod native_uikit;
pub(crate) use native_uikit::UiState;

fn range(bank: &[u8], offset: i64, len: i64) -> Result<&[u8], String> {
    let offset = usize::try_from(offset).map_err(|_| "UIKit negative offset")?;
    let len = usize::try_from(len).map_err(|_| "UIKit negative length")?;
    let end = offset
        .checked_add(len)
        .filter(|&n| n <= bank.len())
        .ok_or("UIKit bank bounds")?;
    Ok(&bank[offset..end])
}
fn range_mut(bank: &mut [u8], offset: i64, len: i64) -> Result<&mut [u8], String> {
    let offset = usize::try_from(offset).map_err(|_| "UIKit negative offset")?;
    let len = usize::try_from(len).map_err(|_| "UIKit negative length")?;
    let end = offset
        .checked_add(len)
        .filter(|&n| n <= bank.len())
        .ok_or("UIKit bank bounds")?;
    Ok(&mut bank[offset..end])
}
fn text(bank: &[u8], offset: i64, len: i64) -> Result<&str, String> {
    std::str::from_utf8(range(bank, offset, len)?).map_err(|_| "UIKit UTF-8".to_owned())
}
pub(crate) fn invoke(
    state: &mut UiState,
    op: i64,
    args: [i64; 4],
    bank: &mut [u8],
) -> Result<i64, String> {
    let [id, a, b, c] = args;
    fn words<const N: usize>(bank: &[u8], offset: i64) -> Result<[i64; N], String> {
        let bytes = range(bank, offset, (N * 8) as i64)?;
        let mut result = [0; N];
        for (word, chunk) in result.iter_mut().zip(bytes.as_chunks::<8>().0) {
            *word = i64::from_le_bytes(*chunk);
        }
        Ok(result)
    }
    Ok(match op {
        1480 => state.scene_create(id, a, b, c),
        1481 => state.scene_camera(id, words::<6>(bank, a)?),
        1482 => {
            let w = words::<16>(bank, a)?;
            let shape = text(bank, w[0], w[1])?;
            let albedo = text(bank, w[2], w[3])?;
            state.scene_mesh(
                id,
                shape,
                albedo,
                w[4..].try_into().expect("descriptor shape"),
            )
        }
        1483 => state.scene_light(id, words::<12>(bank, a)?),
        1484 => state.scene_attach(id, a),
        1485 => state.scene_close(id),
        1486 => state.scene_status(id),
        1487 => state.scene_postfx(id, words::<8>(bank, a)?),
        1488 => state.scene_shadow_map(id, words::<9>(bank, a)?),
        830 => state.create(text(bank, id, a)?, b, c),
        831 => {
            let data = range(bank, a, 48)?;
            let mut words = [0i64; 6];
            for (part, word) in data.as_chunks::<8>().0.iter().zip(words.iter_mut()) {
                *word = i64::from_le_bytes(*part);
            }
            state.widget(
                id,
                words[0],
                text(bank, words[4], words[5])?,
                words[1],
                words[2],
                words[3],
            )
        }
        832 => {
            if !(0..=1).contains(&a) {
                return Ok(-3);
            }
            state.begin(id, a == 1, b, c)
        }
        833 => state.end(id),
        834 => state.background(id, a),
        835 => state.show(id),
        836 => state.wait(id, a),
        837 => state.close(id),
        838 => state.capture(id, text(bank, a, b)?, c),
        839 => state.status(id),
        1230 => {
            if !(0..=2).contains(&b) {
                return Ok(-3);
            }
            let data = range(bank, a, 48)?;
            let mut words = [0i64; 6];
            for (part, word) in data.as_chunks::<8>().0.iter().zip(words.iter_mut()) {
                *word = i64::from_le_bytes(*part);
            }
            let kind = text(bank, words[0], words[1])?;
            let label = text(bank, words[2], words[3])?;
            let props = text(bank, words[4], words[5])?;
            if b == 2 {
                if !label.is_empty() {
                    return Ok(-3);
                }
                state.root_layout(id, kind, props)
            } else {
                state.element(id, kind, label, props, b == 1)
            }
        }
        1231 => state.poll_event(id, a),
        1232 => state.event_value(id),
        1233 => state.event_dropped(id),
        1234 => {
            let data = range(bank, a, 56)?;
            let mut words = [0i64; 7];
            for (part, word) in data.as_chunks::<8>().0.iter().zip(words.iter_mut()) {
                *word = i64::from_le_bytes(*part);
            }
            state.convenience(
                id,
                words[0],
                text(bank, words[5], words[6])?,
                [words[1], words[2], words[3], words[4]],
            )
        }
        1235 => state.signal_get(id, a),
        1236 => state.signal_set(id, a, b),
        1237 => state.signal_get_string(id, a, range_mut(bank, b, c)?),
        1238 => state.signal_set_string(id, a, text(bank, b, c)?),
        1239 => state.open_mui(text(bank, id, a)?),
        1270 => state.signal_get_named(id, text(bank, a, b)?),
        1271 => state.signal_set_named(id, text(bank, a, b)?, c),
        1272 => {
            let bytes = range(bank, a, 32)?;
            let mut words = [0i64; 4];
            for (slot, chunk) in words.iter_mut().zip(bytes.as_chunks::<8>().0) {
                *slot = i64::from_le_bytes(*chunk);
            }
            let name = text(bank, words[0], words[1])?.to_string();
            state.signal_get_named_string(id, &name, range_mut(bank, words[2], words[3])?)
        }
        1273 => {
            let bytes = range(bank, a, 32)?;
            let mut words = [0i64; 4];
            for (slot, chunk) in words.iter_mut().zip(bytes.as_chunks::<8>().0) {
                *slot = i64::from_le_bytes(*chunk);
            }
            let name = text(bank, words[0], words[1])?;
            let value = text(bank, words[2], words[3])?;
            state.signal_set_named_string(id, name, value)
        }
        1274 => state.replace_content(id, a, b),
        1470 => state.glass_create(id, a, b, c),
        1471 => state.glass_radius(id, a),
        1472 => state.glass_show(id),
        1473 => state.glass_wait(id, a),
        1474 => state.glass_close(id),
        1475 => state.glass_status(id),
        1476 => state.glass_available(),
        _ => return Err("unknown UIKit operation".into()),
    })
}
