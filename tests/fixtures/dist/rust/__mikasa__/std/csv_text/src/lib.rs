#![allow(dead_code, unused_imports, unused_mut, unused_variables, clippy::all)]


use std::mem;

// In-memory UTF-8 CSV. The same implementation is included into the VM and
// generated Rust; the separate native stream CSV does not use this API.
pub const CSV_TEXT_LIMIT: usize = 256 * 1024;
pub const CSV_ROW_LIMIT: usize = 4096;
pub const CSV_FIELD_LIMIT: usize = 16_384;

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Start,
    Bare,
    Quoted,
    Closed,
}

fn field(bytes: &mut Vec<u8>, row: &mut Vec<String>, fields: &mut usize) -> Result<(), String> {
    if *fields >= CSV_FIELD_LIMIT {
        return Err("csv_limit".into());
    }
    // Quote handling removes only ASCII bytes; UTF-8 remains intact.
    let value = String::from_utf8(mem::take(bytes)).map_err(|_| "csv_utf8")?;
    row.push(value);
    *fields += 1;
    Ok(())
}

fn row(rows: &mut Vec<Vec<String>>, row: &mut Vec<String>) -> Result<(), String> {
    if rows.len() >= CSV_ROW_LIMIT {
        return Err("csv_limit".into());
    }
    rows.push(mem::take(row));
    Ok(())
}

fn syntax(offset: usize) -> String {
    format!("csv_syntax:{offset}")
}

/// Empty input means zero records; a blank record contains one empty field.
pub fn parse(text: &str) -> Result<Vec<Vec<String>>, String> {
    if text.len() > CSV_TEXT_LIMIT {
        return Err("csv_limit".into());
    }
    let input = text.as_bytes();
    let mut records = Vec::new();
    let mut current = Vec::new();
    let mut bytes = Vec::new();
    let mut fields = 0;
    let mut state = State::Start;
    let mut i = 0;
    while let Some(&byte) = input.get(i) {
        if state == State::Quoted {
            if byte == b'"' {
                state = State::Closed;
            } else {
                bytes.push(byte);
            }
        } else {
            match byte {
                b'"' => match state {
                    State::Start => state = State::Quoted,
                    State::Closed => {
                        bytes.push(b'"');
                        state = State::Quoted;
                    }
                    _ => return Err(syntax(i)),
                },
                b',' => {
                    field(&mut bytes, &mut current, &mut fields)?;
                    state = State::Start;
                }
                b'\r' | b'\n' => {
                    if byte == b'\r' {
                        if input.get(i + 1) != Some(&b'\n') {
                            return Err(syntax(i));
                        }
                        i += 1;
                    }
                    field(&mut bytes, &mut current, &mut fields)?;
                    row(&mut records, &mut current)?;
                    state = State::Start;
                }
                _ if state == State::Closed => return Err(syntax(i)),
                _ => {
                    bytes.push(byte);
                    state = State::Bare;
                }
            }
        }
        i += 1;
    }
    if state == State::Quoted {
        return Err(syntax(i));
    }
    if !current.is_empty() || state != State::Start {
        field(&mut bytes, &mut current, &mut fields)?;
        row(&mut records, &mut current)?;
    }
    Ok(records)
}

/// Always quote fields and use CRLF. Build the whole bounded output or fail.
pub fn stringify(records: &[Vec<String>]) -> Result<String, String> {
    if records.len() > CSV_ROW_LIMIT {
        return Err("csv_limit".into());
    }
    let mut output = String::new();
    let mut remaining_fields = CSV_FIELD_LIMIT;
    for record in records {
        if record.is_empty() {
            return Err("csv_empty_row".into());
        }
        if record.len() > remaining_fields {
            return Err("csv_limit".into());
        }
        remaining_fields -= record.len();
        for (index, field) in record.iter().enumerate() {
            // Check before scanning a caller-created, arbitrarily large field.
            let separator = usize::from(index != 0);
            let remaining = CSV_TEXT_LIMIT - output.len();
            let size = field.len().checked_add(2 + separator).ok_or("csv_limit")?;
            if size > remaining || field.bytes().filter(|&ch| ch == b'"').count() > remaining - size
            {
                return Err("csv_limit".into());
            }
            if index != 0 {
                output.push(',');
            }
            output.push('"');
            for (i, part) in field.split('"').enumerate() {
                if i != 0 {
                    output.push_str("\"\"");
                }
                output.push_str(part);
            }
            output.push('"');
        }
        if output.len() > CSV_TEXT_LIMIT - 2 {
            return Err("csv_limit".into());
        }
        output.push_str("\r\n");
    }
    Ok(output)
}

/// Parse and serialize canonical CSV without exposing the intermediate table.
pub fn normalize(text: &str) -> Result<String, String> {
    stringify(&parse(text)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_newlines_empty_fields_and_utf8_round_trip() {
        let records = parse("a,\"b,c\",\"x\"\"y\"\r\n\"café\nlin\",,\n\n").unwrap();
        assert_eq!(
            records,
            vec![
                vec!["a", "b,c", "x\"y"],
                vec!["café\nlin", "", ""],
                vec![""],
            ]
        );
        let encoded = stringify(&records).unwrap();
        assert_eq!(
            encoded,
            "\"a\",\"b,c\",\"x\"\"y\"\r\n\"café\nlin\",\"\",\"\"\r\n\"\"\r\n"
        );
        assert_eq!(parse(&encoded).unwrap(), records);
        assert!(parse("").unwrap().is_empty());
        assert_eq!(parse("a,").unwrap()[0][1], "");
    }

    #[test]
    fn fail_closed_no_partial_records() {
        assert_eq!(parse("\"x\"z"), Err("csv_syntax:3".into()));
        assert_eq!(parse("a,\"子"), Err("csv_syntax:6".into()));
        assert_eq!(parse("a\rb"), Err("csv_syntax:1".into()));
        assert_eq!(
            parse(&"a\n".repeat(CSV_ROW_LIMIT + 1)),
            Err("csv_limit".into())
        );
        assert_eq!(parse(&",".repeat(CSV_FIELD_LIMIT)), Err("csv_limit".into()));
        assert_eq!(stringify(&[vec![]]), Err("csv_empty_row".into()));
        assert_eq!(
            stringify(&[vec!["\"".repeat(CSV_TEXT_LIMIT / 2)]]),
            Err("csv_limit".into())
        );
    }
}

