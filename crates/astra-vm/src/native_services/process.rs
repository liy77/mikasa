//! Checked ABI for process builders, owned children and terminal streams.
#[allow(dead_code)]
mod process_engine {
    use super::super::__mikasa_host_process;
    include!("../../../../std/native_process.rs");
}
#[allow(dead_code)]
#[path = "../../../../std/native_terminal.rs"]
mod terminal;
pub(super) use process_engine::ProcessRegistry;
fn range(bank: &[u8], offset: i64, len: i64) -> Result<std::ops::Range<usize>, String> {
    let a = usize::try_from(offset).map_err(|_| "negative service offset")?;
    let n = usize::try_from(len).map_err(|_| "negative service length")?;
    let b = a
        .checked_add(n)
        .filter(|&b| b <= bank.len() && n <= 65536)
        .ok_or("service buffer out of range")?;
    Ok(a..b)
}
fn text(bank: &[u8], offset: i64, len: i64) -> Result<&str, String> {
    std::str::from_utf8(&bank[range(bank, offset, len)?])
        .map_err(|_| "invalid service UTF-8".to_owned())
}
fn words<const N: usize>(bank: &[u8], offset: i64) -> Result<[i64; N], String> {
    let data = &bank[range(bank, offset, (N * 8) as i64)?];
    let mut out = [0i64; N];
    for (chunk, value) in data.as_chunks::<8>().0.iter().zip(out.iter_mut()) {
        *value = i64::from_le_bytes(*chunk);
    }
    Ok(out)
}
pub(super) fn process(
    state: &mut ProcessRegistry,
    op: i64,
    [a, b, c, d]: [i64; 4],
    bank: &mut [u8],
) -> Result<i64, String> {
    Ok(match op {
        1080 => state.create(text(bank, a, b)?),
        1081 => state.arg(a, text(bank, b, c)?),
        1082 => state.cwd(a, text(bank, b, c)?),
        1083 => {
            let [v, n] = words::<2>(bank, d)?;
            state.env(a, text(bank, b, c)?, Some(text(bank, v, n)?))
        }
        1084 => state.env(a, text(bank, b, c)?, None),
        1085 => match b {
            0 | 1 => state.clear_env(a, b == 1),
            -1 | -9 => state.fail(a, b),
            _ => -1,
        },
        1086 => state.input(a, &bank[range(bank, b, c)?]),
        1087 => state.spawn(a, b, false),
        1088 => state.close(a),
        1089 => state.child_pid(a),
        1090 => state.child_wait(a, b),
        1091 => state.child_kill(a),
        1092 => i64::from(state.child_done(a)),
        1093 => state.child_status(a),
        1094 => state.output_len(a, b),
        1095 => {
            let [offset, len] = words::<2>(bank, d)?;
            let dst = range(bank, offset, len)?;
            if !(0..=3).contains(&b) {
                return Ok(-1);
            }
            let n = state.output_into(a, b % 2, c, &mut bank[dst.clone()]);
            if b >= 2
                && n >= 0
                && std::str::from_utf8(&bank[dst.start..dst.start + n as usize]).is_err()
            {
                return Ok(-1);
            }
            n
        }
        1096 => state.child_close(a),
        1097 => state.status(a),
        1098 => i64::from(state.child_valid(a)),
        1099 => state.spawn(a, b, true),
        _ => return Err("unknown process operation".into()),
    })
}
pub(super) fn terminal(op: i64, [a, b, c, d]: [i64; 4], bank: &[u8]) -> Result<i64, String> {
    if !(1..=2).contains(&a) {
        return Ok(-1);
    }
    Ok(match op {
        1100 => terminal::terminal_is_tty(a),
        1101 => terminal::terminal_colors(a),
        1102 => terminal::terminal_size_axis(a, b),
        1103 => {
            if !(0..=1).contains(&d) {
                return Ok(-1);
            }
            terminal::terminal_write(a, text(bank, b, c)?, d == 1)
        }
        1104 => {
            // A negative word is the style itself; otherwise it is where it is.
            let [fg, bg, flags] = if d < 0 {
                let style = -(d + 1);
                [
                    (style >> 32) - 1,
                    ((style >> 6) & 0x3ff_ffff) - 1,
                    style & 63,
                ]
            } else {
                words::<3>(bank, d)?
            };
            terminal::terminal_styled(a, text(bank, b, c)?, fg, bg, flags)
        }
        1105 => {
            let [r, g, blue, flags] = words::<4>(bank, d)?;
            terminal::terminal_rgb(a, text(bank, b, c)?, r, g, blue, flags)
        }
        1106 => terminal::terminal_action(a, b),
        1107 => terminal::terminal_cursor_to(a, b, c),
        1108 => terminal::terminal_cursor_move(a, b, c),
        1109 => terminal::terminal_flush(a),
        1247 => terminal::reuse_row(a, text(bank, b, c)?, d),
        1240 => {
            let [fg, bg, flags] = words::<3>(bank, d)?;
            terminal::terminal_paint(a, text(bank, b, c)?, fg, bg, flags)
        }
        1241 => terminal::terminal_widget(a, 0, text(bank, b, c)?, d, 0),
        1242 => terminal::terminal_widget(a, 1, text(bank, b, c)?, d, 0),
        1243 => terminal::terminal_progress(a, b, c, d),
        1244 => terminal::terminal_key(a, b),
        1245 => {
            let [selected, timeout] = words::<2>(bank, d)?;
            terminal::terminal_menu(a, text(bank, b, c)?, selected, timeout)
        }
        1246 => terminal::terminal_picker(a, b, c),
        _ => return Err("unknown terminal operation".into()),
    })
}
