//! Host-native utilities, independent of the compiler and VM.
use std::cell::Cell;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

mod borrowed;
mod full;
mod parallel;
mod projected;

use clap::Args;
use serde_json::Value;

#[derive(Args)]
pub struct Jq {
    /// Any jq filter. Paths, .[], length, simple select and | take the fastest route.
    filter: String,
    /// Read these files in order. Use - for stdin (the default).
    files: Vec<PathBuf>,
    /// Output strings without JSON quotes.
    #[arg(short = 'r', long)]
    raw_output: bool,
    /// Emit one compact JSON result per line.
    #[arg(short = 'c', long)]
    compact_output: bool,
    /// Exit 1 for a last output of false/null and 4 for no output.
    #[arg(short = 'e', long)]
    exit_status: bool,
    /// Invoke the filter once with null, without reading input.
    #[arg(short = 'n', long, conflicts_with = "files")]
    null_input: bool,
    /// Flush after each JSON result for long-running streams.
    #[arg(long)]
    unbuffered: bool,
    /// Maximum bytes consumed per input value, including leading whitespace.
    #[arg(long, default_value_t = 16_777_216, value_parser = clap::value_parser!(u64).range(1..=67_108_864))]
    max_value_bytes: u64,
}

enum Op {
    Key(String),
    Index(i64),
    Each,
    Length,
    SelectEq(Vec<Op>, Value, bool),
}

fn filter(query: &str) -> Result<Vec<Op>, &'static str> {
    if query.len() > 4096 {
        return Err("filter exceeds 4096 bytes");
    }
    let mut rest = query.trim();
    let mut ops = Vec::new();
    loop {
        if let Some(predicate) = rest.strip_prefix("select") {
            let predicate = predicate
                .trim_start()
                .strip_prefix('(')
                .ok_or("expected ( after select")?;
            let mut steps = Vec::new();
            let pred = path(predicate.trim_start(), &mut steps)?;
            if steps.len() > 64 || steps.iter().any(|step| matches!(step, Op::Each)) {
                return Err("select expects a single key/index path");
            }
            let (right, negate) = if let Some(s) = pred.strip_prefix("==") {
                (s, false)
            } else if let Some(s) = pred.strip_prefix("!=") {
                (s, true)
            } else {
                return Err("expected == or != in select");
            };
            let right = right.trim_start();
            let (expected, closing) = if right.starts_with('"') {
                let mut strings = serde_json::Deserializer::from_str(right).into_iter::<String>();
                let expected = strings
                    .next()
                    .and_then(Result::ok)
                    .ok_or("invalid select string")?;
                (Value::String(expected), &right[strings.byte_offset()..])
            } else if let Some(s) = right.strip_prefix("true") {
                (Value::Bool(true), s)
            } else if let Some(s) = right.strip_prefix("false") {
                (Value::Bool(false), s)
            } else if let Some(s) = right.strip_prefix("null") {
                (Value::Null, s)
            } else {
                return Err("select compares a path to a string, boolean or null");
            };
            rest = closing
                .trim_start()
                .strip_prefix(')')
                .ok_or("expected ) after select")?
                .trim_start();
            ops.push(Op::SelectEq(steps, expected, negate));
        } else if let Some(next) = rest.strip_prefix("length") {
            ops.push(Op::Length);
            rest = next.trim_start();
        } else {
            rest = path(rest, &mut ops)?;
        }
        if ops.len() > 64 {
            return Err("filter exceeds 64 operations");
        }
        if rest.is_empty() {
            return Ok(ops);
        }
        rest = rest
            .strip_prefix('|')
            .ok_or("expected | between filters")?
            .trim_start();
    }
}

fn path<'s>(mut rest: &'s str, ops: &mut Vec<Op>) -> Result<&'s str, &'static str> {
    rest = rest.strip_prefix('.').ok_or("expected . or length")?;
    // An initial dot is identity before a bracket or a complete stage.
    let mut field = !rest.is_empty()
        && !rest.starts_with(['[', '|', '=', '!'])
        && !rest.starts_with(char::is_whitespace);
    loop {
        if field {
            let mut len = 0;
            for b in rest.bytes() {
                if b.is_ascii_alphabetic() || b == b'_' || (len > 0 && b.is_ascii_digit()) {
                    len += 1;
                } else {
                    break;
                }
            }
            if len == 0 {
                return Err("expected field name");
            }
            ops.push(Op::Key(rest[..len].into()));
            rest = &rest[len..];
        } else if let Some(next) = rest.strip_prefix('[') {
            rest = next.trim_start();
            if let Some(next) = rest.strip_prefix(']') {
                ops.push(Op::Each);
                rest = next;
            } else if rest.starts_with('"') {
                let mut strings = serde_json::Deserializer::from_str(rest).into_iter::<String>();
                let key = strings
                    .next()
                    .and_then(Result::ok)
                    .ok_or("invalid quoted field")?;
                rest = rest[strings.byte_offset()..].trim_start();
                rest = rest.strip_prefix(']').ok_or("expected closing ]")?;
                ops.push(Op::Key(key));
            } else {
                let end = rest.find(']').ok_or("expected closing ]")?;
                let index = rest[..end]
                    .trim()
                    .parse()
                    .map_err(|_| "expected integer index")?;
                ops.push(Op::Index(index));
                rest = &rest[end + 1..];
            }
        }
        rest = rest.trim_start();
        if let Some(next) = rest.strip_prefix('.') {
            rest = next;
            field = true;
        } else if rest.starts_with('[') {
            field = false;
        } else {
            break;
        }
    }
    Ok(rest)
}

enum Failure {
    Input(String),
    Filter(&'static str),
    Program(String),
    Io(io::Error),
}
type ResultRow = Result<(), Failure>;

#[derive(Clone, Copy)]
enum Output<'a> {
    Value(&'a Value),
    String(&'a str),
    // Already encoded raw records; produced only by ordered file workers.
    Batch(&'a [u8], bool),
}

impl<'a> Output<'a> {
    fn as_str(self) -> Option<&'a str> {
        match self {
            Self::Value(v) => v.as_str(),
            Self::String(s) => Some(s),
            Self::Batch(_, _) => unreachable!("batch is only emitted to the final sink"),
        }
    }

    fn equals(self, expected: &Value) -> bool {
        match self {
            Self::Value(v) => v == expected,
            Self::String(s) => expected.as_str() == Some(s),
            Self::Batch(_, _) => unreachable!("batch is only emitted to the final sink"),
        }
    }

    fn false_or_null(self) -> bool {
        matches!(self, Self::Value(Value::Null | Value::Bool(false)))
    }

    fn write(self, out: &mut impl Write, compact: bool) -> serde_json::Result<()> {
        match (self, compact) {
            (Self::Value(v), true) => serde_json::to_writer(out, v),
            (Self::Value(v), false) => serde_json::to_writer_pretty(out, v),
            (Self::String(s), true) => serde_json::to_writer(out, s),
            (Self::String(s), false) => serde_json::to_writer_pretty(out, s),
            (Self::Batch(_, _), _) => unreachable!("batch is only emitted to the final sink"),
        }
    }
}

fn select(value: &Value, ops: &[Op], sink: &mut dyn FnMut(Output<'_>) -> ResultRow) -> ResultRow {
    let Some((op, tail)) = ops.split_first() else {
        return sink(Output::Value(value));
    };
    let null = Value::Null;
    match op {
        Op::Key(key) => match value {
            Value::Object(obj) => select(obj.get(key).unwrap_or(&null), tail, sink),
            Value::Null => select(value, tail, sink),
            _ => Err(Failure::Filter("field selection expects an object")),
        },
        Op::Index(index) => match value {
            Value::Array(items) => {
                let offset = usize::try_from(index.unsigned_abs()).ok();
                let offset = if *index < 0 {
                    offset.and_then(|i| items.len().checked_sub(i))
                } else {
                    offset
                };
                select(
                    offset.and_then(|i| items.get(i)).unwrap_or(&null),
                    tail,
                    sink,
                )
            }
            Value::Null => select(value, tail, sink),
            _ => Err(Failure::Filter("index selection expects an array")),
        },
        Op::Each => match value {
            Value::Object(obj) => obj.values().try_for_each(|v| select(v, tail, sink)),
            Value::Array(items) => items.iter().try_for_each(|v| select(v, tail, sink)),
            _ => Err(Failure::Filter("iteration expects an array or object")),
        },
        Op::SelectEq(steps, expected, negate) => {
            let mut selected = false;
            select(value, steps, &mut |v| {
                selected = v.equals(expected) != *negate;
                Ok(())
            })?;
            if selected {
                select(value, tail, sink)
            } else {
                Ok(())
            }
        }
        Op::Length => {
            let count = match value {
                Value::Null => 0,
                Value::String(s) => s.chars().count(),
                Value::Array(items) => items.len(),
                Value::Object(obj) => obj.len(),
                _ => {
                    return Err(Failure::Filter(
                        "length expects null, a string, array or object",
                    ))
                }
            };
            select(&Value::from(count), tail, sink)
        }
    }
}

// serde streams one document at a time. Keep its parser/lookahead alive but
// replenish the byte budget only when a complete value has been consumed.
struct BudgetRead<'a, R> {
    reader: R,
    remaining: &'a Cell<u64>,
}
impl<R: Read> Read for BudgetRead<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let left = self.remaining.get();
        if left == 0 {
            return Err(io::Error::other("input value exceeds --max-value-bytes"));
        }
        let limit = (left as usize).min(buf.len());
        let count = self.reader.read(&mut buf[..limit])?;
        self.remaining.set(left - count as u64);
        Ok(count)
    }
}

fn stream(
    r: impl Read,
    limit: u64,
    ops: &[Op],
    sink: &mut impl FnMut(Output<'_>) -> ResultRow,
) -> ResultRow {
    let remaining = Cell::new(limit + 1);
    let mut stream = serde_json::Deserializer::from_reader(BudgetRead {
        reader: r,
        remaining: &remaining,
    })
    .into_iter::<Value>();
    let mut offset = 0;
    while let Some(row) = stream.next() {
        let value = row.map_err(|e| {
            if e.is_io() && remaining.get() > 0 {
                Failure::Io(e.into())
            } else {
                Failure::Input(e.to_string())
            }
        })?;
        let end = stream.byte_offset();
        if end.saturating_sub(offset) as u64 > limit {
            return Err(Failure::Input(
                "input value exceeds --max-value-bytes".into(),
            ));
        }
        offset = end;
        remaining.set(limit + 1);
        select(&value, ops, sink)?;
    }
    Ok(())
}

// A regular file can use serde's slice parser, avoiding one Read::read call
// for every JSON byte. Parse bounded batches, retaining the final value if
// it reaches the end of a batch (a number could continue) and all unread
// leading whitespace. For a large value spanning batches, switch to the
// original reader parser without replaying emitted rows. This preserves
// arbitrary JSON streams, value budgets, and partial output on errors.
const FILE_BATCH_BYTES: usize = 256 * 1024;

fn stream_file(
    mut file: File,
    limit: u64,
    ops: &[Op],
    parallel_raw: bool,
    compact: bool,
    sink: &mut impl FnMut(Output<'_>) -> ResultRow,
) -> ResultRow {
    let metadata = file.metadata().ok();
    if limit < (2 * FILE_BATCH_BYTES) as u64
        || !metadata.as_ref().is_some_and(|meta| meta.is_file())
    {
        return stream(BufReader::new(file), limit, ops, sink);
    }
    let mut projection = projected::Projection::for_ops(ops);
    let workers = if parallel_raw
        && projection.is_some()
        && metadata
            .as_ref()
            .is_some_and(|meta| meta.len() >= parallel::MIN_FILE_BYTES)
    {
        parallel::workers(ops)
    } else {
        1
    };
    let batch_bytes = if workers > 1 {
        parallel::MAX_BATCH_BYTES.min((limit / 2) as usize)
    } else {
        FILE_BATCH_BYTES
    };
    let mut bytes = Vec::with_capacity(2 * batch_bytes);
    loop {
        let pending = bytes.len();
        bytes.resize(pending + batch_bytes, 0);
        let count = loop {
            match file.read(&mut bytes[pending..]) {
                Ok(n) => break n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    bytes.truncate(pending);
                    // Preserve any valid output before a read error by letting
                    // the reader parser handle the pending prefix and error.
                    struct FailedRead(io::Error);
                    impl Read for FailedRead {
                        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                            Err(io::Error::new(self.0.kind(), self.0.to_string()))
                        }
                    }
                    return stream(bytes.as_slice().chain(FailedRead(e)), limit, ops, sink);
                }
            }
        };
        bytes.truncate(pending + count);
        let mut consumed = 0;
        let parallel_result = if workers > 1 {
            if let Some(project) = &projection {
                parallel::process(
                    &bytes,
                    count == 0,
                    parallel::Settings {
                        limit,
                        workers,
                        compact,
                    },
                    ops,
                    project,
                    sink,
                )?
            } else {
                None
            }
        } else {
            None
        };
        if let Some((prefix, fallback)) = parallel_result {
            consumed = prefix;
            if fallback {
                projection = None;
            }
        } else if let Some(project) = &projection {
            // One complete object per line is a common streaming format.
            // Accept it only after a complete JSON parse, not by assuming
            // line breaks or the requested fields imply valid input.
            let mut end = 0;
            while end < bytes.len() {
                let begin = end;
                end = match memchr::memchr(b'\n', &bytes[begin..]) {
                    Some(pos) => begin + pos + 1,
                    None if count == 0 => bytes.len(),
                    None => break,
                };
                let Some(last_byte) = bytes[begin..end]
                    .iter()
                    .rposition(|b| !matches!(b, b' ' | b'\n' | b'\r' | b'\t'))
                else {
                    continue;
                };
                let next = begin + last_byte + 1;
                let row = match project.parse(&bytes[consumed..next]) {
                    Ok(row) => row,
                    Err(_) => {
                        // Pretty JSON, non-object roots, or several values
                        // on one line use the general streaming parser.
                        projection = None;
                        break;
                    }
                };
                if next.saturating_sub(consumed) as u64 > limit {
                    return Err(Failure::Input(
                        "input value exceeds --max-value-bytes".into(),
                    ));
                }
                consumed = next;
                project.select(&row, ops, sink)?;
            }
        }
        if projection.is_none() {
            let base = consumed;
            let mut rows = serde_json::Deserializer::from_slice(&bytes[base..])
                .into_iter::<borrowed::Borrowed>();
            while let Some(row) = rows.next() {
                let value = match row {
                    Ok(value) => value,
                    Err(err) if count != 0 && err.is_eof() => break,
                    Err(_) => {
                        // Re-run only the unconsumed suffix with the reader parser.
                        return stream(
                            (&bytes[consumed..]).chain(BufReader::new(file)),
                            limit,
                            ops,
                            sink,
                        );
                    }
                };
                let next = base + rows.byte_offset();
                if count != 0 && next == bytes.len() {
                    break;
                }
                if next.saturating_sub(consumed) as u64 > limit {
                    return Err(Failure::Input(
                        "input value exceeds --max-value-bytes".into(),
                    ));
                }
                consumed = next;
                value.select(ops, sink)?;
            }
        }
        if count == 0 {
            return Ok(());
        }
        // Never discard whitespace preceding the next value; it counts
        // against that value's size budget. Long unfinished input takes the
        // same bounded reader path as stdin.
        if bytes.len() - consumed > batch_bytes {
            return stream(
                (&bytes[consumed..]).chain(BufReader::new(file)),
                limit,
                ops,
                sink,
            );
        }
        bytes.copy_within(consumed.., 0);
        bytes.truncate(bytes.len() - consumed);
    }
}
impl Jq {
    pub fn run(self) -> ExitCode {
        let (ops, program) = match filter(&self.filter) {
            Ok(ops) => (ops, None),
            Err(_) => match full::Program::new(&self.filter) {
                Ok(program) => (Vec::new(), Some(program)),
                Err(e) => {
                    eprintln!("jq: invalid filter: {e}");
                    return ExitCode::from(3);
                }
            },
        };
        let stdin = io::stdin();
        let mut out = BufWriter::with_capacity(FILE_BATCH_BYTES, io::stdout().lock());
        let mut status = 4;
        let mut sink = |value: Output<'_>| {
            if let Output::Batch(bytes, last) = value {
                out.write_all(bytes).map_err(Failure::Io)?;
                status = u8::from(last);
                return Ok(());
            }
            if let Some(s) = value.as_str().filter(|_| self.raw_output) {
                out.write_all(s.as_bytes()).map_err(Failure::Io)?;
            } else {
                value
                    .write(&mut out, self.compact_output)
                    .map_err(|e| Failure::Io(e.into()))?;
            }
            out.write_all(b"\n").map_err(Failure::Io)?;
            if self.unbuffered {
                out.flush().map_err(Failure::Io)?;
            }
            status = u8::from(value.false_or_null());
            Ok(())
        };
        let result = if let Some(program) = &program {
            let mut each = |value: Output<'_>| match value {
                Output::Value(value) => program.run(value, &mut sink),
                Output::String(s) => program.run(&Value::from(s), &mut sink),
                Output::Batch(..) => unreachable!("batches only come from the direct route"),
            };
            if self.null_input {
                each(Output::Value(&Value::Null)).map_err(|e| (PathBuf::from("-"), e))
            } else {
                let files = if self.files.is_empty() {
                    vec![PathBuf::from("-")]
                } else {
                    self.files
                };
                files.into_iter().try_for_each(|path| {
                    let result = if path == Path::new("-") {
                        stream(stdin.lock(), self.max_value_bytes, &[], &mut each)
                    } else {
                        File::open(&path).map_err(Failure::Io).and_then(|file| {
                            stream(BufReader::new(file), self.max_value_bytes, &[], &mut each)
                        })
                    };
                    result.map_err(|e| (path, e))
                })
            }
        } else if self.null_input {
            select(&Value::Null, &ops, &mut sink).map_err(|e| (PathBuf::from("-"), e))
        } else {
            let files = if self.files.is_empty() {
                vec![PathBuf::from("-")]
            } else {
                self.files
            };
            files.into_iter().try_for_each(|path| {
                let result = if path == Path::new("-") {
                    stream(stdin.lock(), self.max_value_bytes, &ops, &mut sink)
                } else {
                    File::open(&path).map_err(Failure::Io).and_then(|file| {
                        stream_file(
                            file,
                            self.max_value_bytes,
                            &ops,
                            self.raw_output && !self.unbuffered,
                            self.compact_output,
                            &mut sink,
                        )
                    })
                };
                result.map_err(|e| (path, e))
            })
        };
        match result {
            Err((path, Failure::Input(err))) => {
                eprintln!("jq: {}: {err}", path.display());
                ExitCode::from(4)
            }
            Err((path, Failure::Filter(err))) => {
                eprintln!("jq: {}: {err}", path.display());
                ExitCode::from(5)
            }
            Err((path, Failure::Program(err))) => {
                eprintln!("jq: {}: {err}", path.display());
                ExitCode::from(5)
            }
            Err((path, Failure::Io(err))) if err.kind() != io::ErrorKind::BrokenPipe => {
                eprintln!("jq: {}: {err}", path.display());
                ExitCode::from(2)
            }
            Err(_) => ExitCode::SUCCESS,
            Ok(()) => match out.flush() {
                Ok(()) if self.exit_status => ExitCode::from(status),
                Ok(()) => ExitCode::SUCCESS,
                Err(err) if err.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
                Err(err) => {
                    eprintln!("jq: stdout: {err}");
                    ExitCode::from(2)
                }
            },
        }
    }
}
