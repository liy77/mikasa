#![allow(dead_code, unused_imports, unused_mut, unused_variables, clippy::all)]
#[allow(dead_code)]
pub trait __MikasaUtf8 {
    fn byte_len(&self) -> i64;
    fn byte_at(&self, index: i64) -> i64;
}
impl __MikasaUtf8 for str {
    fn byte_len(&self) -> i64 {
        self.len() as i64
    }
    fn byte_at(&self, index: i64) -> i64 {
        usize::try_from(index)
            .ok()
            .and_then(|i| self.as_bytes().get(i))
            .map_or(-1, |b| i64::from(*b))
    }
}
pub fn portable_scalar_count(text: &str) -> Result<i64, i64> {
    let size = text.byte_len();
    if size > 65536 {
        return Err(-1);
    }
    let mut offset = 0;
    let mut count = 0;
    while offset < size {
        let byte = text.byte_at(offset);
        if byte < 128 || byte >= 192 {
            count += 1
        }
        offset += 1;
    }
    return Ok(count);
}
pub fn portable_csv_row_count(text: &str) -> Result<i64, i64> {
    let size = text.byte_len();
    if size > 262144 {
        return Err(-1);
    }
    let mut i = 0;
    let mut rows = 0;
    let mut fields = 0;
    let mut state = 0;
    let mut trailing_comma = false;
    while i < size {
        let byte = text.byte_at(i);
        if state == 2 {
            if byte == 34 {
                state = 3
            }
        } else if byte == 34 {
            if state == 0 || state == 3 {
                state = 2
            } else {
                return Err(i);
            }
        } else if byte == 44 {
            fields += 1;
            if fields > 16384 {
                return Err(-1);
            }
            state = 0;
            trailing_comma = true;
        } else if byte == 13 || byte == 10 {
            if byte == 13 {
                if text.byte_at(i + 1) != 10 {
                    return Err(i);
                }
                i += 1;
            }
            fields += 1;
            rows += 1;
            if fields > 16384 || rows > 4096 {
                return Err(-1);
            }
            state = 0;
            trailing_comma = false;
        } else if state == 3 {
            return Err(i);
        } else {
            state = 1;
        }
        i += 1;
    }
    if state == 2 {
        return Err(size);
    }
    if trailing_comma || state != 0 {
        fields += 1;
        rows += 1;
        if fields > 16384 || rows > 4096 {
            return Err(-1);
        }
    }
    return Ok(rows);
}
fn portable_path_sep(byte: i64, windows: bool) -> bool {
    return byte == 47 || (windows && byte == 92);
}
pub fn portable_relative_segments(path: &str, windows: bool) -> Result<i64, i64> {
    let length = path.byte_len();
    if length > 4096 {
        return Err(-1);
    }
    if length == 0 || portable_path_sep(path.byte_at(0), windows) {
        return Err(-2);
    }
    let mut offset = 0;
    let mut start = 0;
    let mut count = 0;
    while offset <= length {
        let byte = path.byte_at(offset);
        if byte == 0 {
            return Err(-4);
        }
        if windows && byte == 58 {
            return Err(-2);
        }
        if offset == length || portable_path_sep(byte, windows) {
            let width = offset - start;
            if width == 2 && path.byte_at(start) == 46 && path.byte_at(start + 1) == 46 {
                return Err(-3);
            }
            if width > 0 && !(width == 1 && path.byte_at(start) == 46) {
                count += 1;
            }
            start = offset + 1;
        }
        offset += 1;
    }
    if count == 0 {
        return Err(-2);
    }
    return Ok(count);
}
pub fn portable_utf8_to_bytes(text: &str) -> Result<Vec<i64>, i64> {
    let size = text.byte_len();
    if size > 65536 {
        return Err(-1);
    }
    let mut buffer: Vec<i64> = vec![];
    for offset in 0..size {
        buffer.push(text.byte_at(offset));
    }
    return Ok(buffer);
}
pub fn portable_scalar_slice_bytes(text: &str, start: i64, end: i64) -> Result<Vec<i64>, i64> {
    let size = text.byte_len();
    if size > 65536 {
        return Err(-1);
    }
    if start < 0 || end < start || end > size {
        return Err(-2);
    }
    let mut first = -1;
    let mut after = -1;
    let mut index = 0;
    let mut cursor = 0;
    while cursor <= size {
        let byte = text.byte_at(cursor);
        if cursor == size || byte < 128 || byte >= 192 {
            if index == start {
                first = cursor
            }
            if index == end {
                after = cursor;
                break;
            }
            index += 1;
        }
        cursor += 1;
    }
    if first < 0 || after < 0 {
        return Err(-2);
    }
    let mut buffer: Vec<i64> = vec![];
    for offset in first..after {
        buffer.push(text.byte_at(offset));
    }
    return Ok(buffer);
}
pub fn portable_utf8_to_scalars(text: &str) -> Result<Vec<i64>, i64> {
    let n = text.byte_len();
    if n > 65536 {
        return Err(-1);
    }
    let mut out: Vec<i64> = vec![];
    let mut i = 0;
    while i < n {
        let lead = text.byte_at(i);
        let mut width = 1;
        let mut scalar = lead;
        if lead >= 240 {
            width = 4;
            scalar = lead % 8
        } else if lead >= 224 {
            width = 3;
            scalar = lead % 16
        } else if lead >= 192 {
            width = 2;
            scalar = lead % 32
        }
        for j in 1..width {
            scalar = scalar * 64 + text.byte_at(i + j) % 64;
        }
        out.push(scalar);
        i += width;
    }
    return Ok(out);
}
pub fn portable_scalars_to_utf8(scalars: &Vec<i64>) -> Result<Vec<i64>, i64> {
    if scalars.len() > 65536 {
        return Err(-1);
    }
    let mut count = 0;
    for i in 0..scalars.len() {
        let scalar = scalars[i];
        if scalar < 0 || scalar > 1114111 || (scalar >= 55296 && scalar <= 57343) {
            return Err(-2);
        }
        let mut width = 1;
        if scalar >= 65536 {
            width = 4
        } else if scalar >= 2048 {
            width = 3
        } else if scalar >= 128 {
            width = 2
        }
        count += width;
    }
    if count > 65536 {
        return Err(-1);
    }
    let mut out: Vec<i64> = vec![];
    for i in 0..scalars.len() {
        let scalar = scalars[i];
        if scalar < 128 {
            out.push(scalar)
        } else if scalar < 2048 {
            out.push(192 + scalar / 64);
            out.push(128 + scalar % 64);
        } else if scalar < 65536 {
            out.push(224 + scalar / 4096);
            out.push(128 + (scalar / 64) % 64);
            out.push(128 + scalar % 64);
        } else {
            out.push(240 + scalar / 262144);
            out.push(128 + (scalar / 4096) % 64);
            out.push(128 + (scalar / 64) % 64);
            out.push(128 + scalar % 64);
        }
    }
    return Ok(out);
}
pub fn portable_utf8_to_utf16(text: &str) -> Result<Vec<i64>, i64> {
    match portable_utf8_to_scalars(text) {
        Ok(scalars) => {
            let mut out: Vec<i64> = vec![];
            for i in 0..scalars.len() {
                let scalar = scalars[i];
                if scalar < 65536 {
                    out.push(scalar)
                } else {
                    let plane = scalar - 65536;
                    out.push(55296 + plane / 1024);
                    out.push(56320 + plane % 1024);
                }
            }
            return Ok(out);
        }
        Err(code) => return Err(code),
    }
}
pub fn portable_utf16_to_scalars(units: &Vec<i64>) -> Result<Vec<i64>, i64> {
    let n = units.len();
    if n > 65536 {
        return Err(-1);
    }
    let mut out: Vec<i64> = vec![];
    let mut i = 0;
    while i < n {
        let unit = units[i];
        if unit < 0 || unit > 65535 {
            return Err(-2);
        }
        if unit >= 55296 && unit < 56320 {
            if i + 1 >= n {
                return Err(-2);
            }
            let second = units[i + 1];
            if second < 56320 || second > 57343 {
                return Err(-2);
            }
            out.push(65536 + (unit - 55296) * 1024 + second - 56320);
            i += 2;
        } else if unit >= 56320 && unit <= 57343 {
            return Err(-2);
        } else {
            out.push(unit);
            i += 1;
        }
    }
    return Ok(out);
}
pub fn portable_utf16_to_utf8(units: &Vec<i64>) -> Result<Vec<i64>, i64> {
    match portable_utf16_to_scalars(units) {
        Ok(scalars) => return portable_scalars_to_utf8(&scalars),
        Err(code) => return Err(code),
    }
}
pub fn portable_csv_column_counts(text: &str) -> Result<Vec<i64>, i64> {
    match portable_csv_row_count(text) {
        Ok(_) => return portable_csv_validated_counts(text),
        Err(code) => return Err(code),
    }
}
fn portable_csv_validated_counts(text: &str) -> Result<Vec<i64>, i64> {
    let mut out: Vec<i64> = vec![];
    let n = text.byte_len();
    let mut quoted = false;
    let mut columns = 1;
    let mut dirty = false;
    let mut i = 0;
    while i < n {
        let byte = text.byte_at(i);
        if byte == 34 {
            quoted = !quoted;
            dirty = true;
        } else if !quoted && byte == 44 {
            columns += 1;
            dirty = true;
        } else if !quoted && (byte == 10 || byte == 13) {
            out.push(columns);
            columns = 1;
            dirty = false;
            if byte == 13 {
                i += 1
            }
        } else {
            dirty = true
        }
        i += 1;
    }
    if dirty {
        out.push(columns)
    }
    return Ok(out);
}
pub fn portable_csv_is_rectangular(text: &str) -> Result<bool, i64> {
    match portable_csv_column_counts(text) {
        Ok(counts) => {
            if counts.len() < 2 {
                return Ok(true);
            }
            let first = counts[0];
            for i in 1..counts.len() {
                if counts[i] != first {
                    return Ok(false);
                }
            }
            return Ok(true);
        }
        Err(code) => return Err(code),
    }
}


