//! Streaming host-native text utility frontends. Deliberately bounded syntax:
//! the command names do not imply GNU awk or ripgrep option parity.
#![forbid(unsafe_code)]

use clap::Args;
use memchr::{memchr, memchr_iter, memmem, memrchr};
use regex::bytes::{Regex, RegexBuilder};
use std::{
    fs::{self, File},
    io::{self, BufRead, BufReader, BufWriter, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

const BLOCK_SIZE: usize = 128 * 1024;

#[derive(Args)]
pub struct Grep {
    /// Pattern, interpreted literally unless -E is supplied.
    pattern: String,
    /// Files, directory trees, or - for stdin (default).
    paths: Vec<PathBuf>,
    /// Literal matching (default).
    #[arg(short = 'F', long, conflicts_with = "regex")]
    fixed_strings: bool,
    /// Enable regular-expression matching.
    #[arg(short = 'E', long)]
    regex: bool,
    /// Ignore case.
    #[arg(short = 'i', long)]
    ignore_case: bool,
    /// Invert selected lines.
    #[arg(short = 'v', long)]
    invert_match: bool,
    /// Prefix selected lines with their one-based line numbers.
    #[arg(short = 'n', long)]
    line_number: bool,
    /// Count selected lines rather than printing them.
    #[arg(short = 'c', long)]
    count: bool,
    /// Print no output; stop after a match.
    #[arg(short = 'q', long, conflicts_with = "count")]
    quiet: bool,
    /// Prefix each match even with one input file.
    #[arg(short = 'H', long, conflicts_with = "no_filename")]
    with_filename: bool,
    /// Don't prefix matches with filenames, even for multiple inputs.
    #[arg(long)]
    no_filename: bool,
    /// Include dot-prefixed files when traversing directories.
    #[arg(long)]
    hidden: bool,
}

#[derive(Args)]
pub struct Awk {
    /// Literal field separator. A space collapses runs of space and tab.
    #[arg(short = 'F', long, default_value = " ")]
    separator: String,
    /// Field projection: e.g. '{print $2}', '{print NR, NF, $1}', or '{print $0}'.
    program: String,
    /// Read files in order; - or no files reads stdin.
    files: Vec<PathBuf>,
}

// Borrow complete records directly from the read buffer; copy only a record
// spanning two read blocks. This removes all per-record heap traffic.
fn each_record(
    input: &mut dyn BufRead,
    mut visit: impl FnMut(&[u8], usize) -> io::Result<bool>,
) -> io::Result<()> {
    let mut pending = Vec::new();
    let mut number = 0;
    loop {
        let bytes = input.fill_buf()?;
        if bytes.is_empty() {
            if !pending.is_empty() {
                visit(&pending, number + 1)?;
            }
            return Ok(());
        }
        let consumed = bytes.len();
        let mut start = 0;
        for end in memchr_iter(b'\n', bytes) {
            number += 1;
            if pending.is_empty() {
                let record = &bytes[start..end];
                if !visit(record.strip_suffix(b"\r").unwrap_or(record), number)? {
                    return Ok(());
                }
            } else {
                pending.extend_from_slice(&bytes[start..end]);
                if !visit(pending.strip_suffix(b"\r").unwrap_or(&pending), number)? {
                    return Ok(());
                }
                pending.clear();
            }
            start = end + 1;
        }
        pending.extend_from_slice(&bytes[start..]);
        input.consume(consumed);
    }
}

// For literal, non-inverted searches where no line number is needed, scan an
// entire read block using SIMD-enabled memmem. Only inspect line boundaries
// for actual hits and the one pending cross-block record; skip unmatched
// lines without a matcher call per line.
fn each_literal_match(
    input: &mut dyn BufRead,
    finder: &memmem::Finder<'_>,
    mut visit: impl FnMut(&[u8], usize) -> io::Result<bool>,
) -> io::Result<()> {
    let mut pending = Vec::new();
    loop {
        let bytes = input.fill_buf()?;
        if bytes.is_empty() {
            if !pending.is_empty() && finder.find(&pending).is_some() {
                visit(&pending, 0)?;
            }
            return Ok(());
        }
        let consumed = bytes.len();
        let mut lines = bytes;
        if !pending.is_empty() {
            let Some(end) = memchr(b'\n', bytes) else {
                pending.extend_from_slice(bytes);
                input.consume(consumed);
                continue;
            };
            pending.extend_from_slice(&bytes[..end]);
            if finder.find(&pending).is_some()
                && !visit(pending.strip_suffix(b"\r").unwrap_or(&pending), 0)?
            {
                return Ok(());
            }
            pending.clear();
            lines = &bytes[end + 1..];
        }
        if let Some(last) = memrchr(b'\n', lines) {
            let complete = &lines[..=last];
            let mut offset = 0;
            while let Some(index) = finder.find(&complete[offset..]) {
                let hit = offset + index;
                let start =
                    memrchr(b'\n', &complete[offset..hit]).map_or(offset, |n| offset + n + 1);
                // The literal cannot contain a newline and this slice ends
                // with one, so the hit's enclosing line always has an end.
                let end = hit + memchr(b'\n', &complete[hit..]).expect("complete line");
                let record = &complete[start..end];
                if !visit(record.strip_suffix(b"\r").unwrap_or(record), 0)? {
                    return Ok(());
                }
                offset = end + 1;
            }
            pending.extend_from_slice(&lines[last + 1..]);
        } else {
            pending.extend_from_slice(lines);
        }
        input.consume(consumed);
    }
}

fn default_stdin(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    if paths.is_empty() {
        vec![PathBuf::from("-")]
    } else {
        paths
    }
}

fn open_records<R>(
    path: &Path,
    stdin: &io::Stdin,
    action: impl FnOnce(&mut dyn BufRead) -> io::Result<R>,
) -> io::Result<R> {
    if path == Path::new("-") {
        action(&mut stdin.lock())
    } else {
        action(&mut BufReader::with_capacity(BLOCK_SIZE, File::open(path)?))
    }
}

fn walk(
    path: &Path,
    hidden: bool,
    visit: &mut impl FnMut(&Path) -> io::Result<bool>,
) -> io::Result<bool> {
    if path == Path::new("-") {
        return visit(path);
    }
    let metadata = fs::symlink_metadata(path)?;
    if metadata.is_file() {
        return visit(path);
    }
    if !metadata.is_dir() {
        return Ok(true); // Do not follow links or open named pipes.
    }
    let mut children = fs::read_dir(path)?.collect::<Result<Vec<_>, _>>()?;
    children.sort_unstable_by_key(|entry| entry.file_name());
    for child in children {
        if !hidden && child.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        if !walk(&child.path(), hidden, visit)? {
            return Ok(false);
        }
    }
    Ok(true)
}

// A binary-safe, case-sensitive literal does not require regex matching per
// line. regex's engine still supplies SIMD-accelerated search for complex
// patterns and Unicode-insensitive fixed strings.
enum Match<'a> {
    Literal(memmem::Finder<'a>),
    Regex(Regex),
}

impl Match<'_> {
    fn is_match(&self, record: &[u8]) -> bool {
        match self {
            Self::Literal(finder) => finder.find(record).is_some(),
            Self::Regex(regex) => regex.is_match(record),
        }
    }
}

fn pattern(options: &Grep) -> Result<Match<'_>, regex::Error> {
    if (options.fixed_strings || !options.regex) && !options.ignore_case {
        return Ok(Match::Literal(memmem::Finder::new(
            options.pattern.as_bytes(),
        )));
    }
    let expression = if options.regex {
        options.pattern.clone()
    } else {
        regex::escape(&options.pattern)
    };
    RegexBuilder::new(&expression)
        .case_insensitive(options.ignore_case)
        .build()
        .map(Match::Regex)
}

impl Grep {
    pub fn run(self) -> ExitCode {
        if self.pattern.contains('\n') {
            eprintln!("grep: pattern must fit one record");
            return ExitCode::from(2);
        }
        let matcher = match pattern(&self) {
            Ok(matcher) => matcher,
            Err(err) => {
                eprintln!("grep: {err}");
                return ExitCode::from(2);
            }
        };
        let paths = default_stdin(self.paths.clone());
        let prefixes = !self.no_filename
            && (self.with_filename || paths.len() > 1 || paths.iter().any(|p| p.is_dir()));
        let stdin = io::stdin();
        let mut out = BufWriter::with_capacity(BLOCK_SIZE, io::stdout().lock());
        let mut selected = false;
        let mut error = false;
        for path in paths {
            let result = walk(&path, self.hidden, &mut |file| {
                let mut count = 0_usize;
                open_records(file, &stdin, |reader| {
                    let mut emit = |record: &[u8], line| {
                        selected = true;
                        count += 1;
                        if self.quiet {
                            return Ok(false);
                        }
                        if !self.count {
                            if prefixes {
                                write!(out, "{}:", file.display())?;
                            }
                            if self.line_number {
                                write!(out, "{line}:")?;
                            }
                            out.write_all(record)?;
                            out.write_all(b"\n")?;
                        }
                        Ok(true)
                    };
                    if let Match::Literal(finder) = &matcher {
                        if !self.invert_match
                            && !self.line_number
                            && !self.pattern.is_empty()
                            && !self.pattern.contains('\r')
                        {
                            return each_literal_match(reader, finder, emit);
                        }
                    }
                    each_record(reader, |record, line| {
                        if matcher.is_match(record) != self.invert_match {
                            emit(record, line)
                        } else {
                            Ok(true)
                        }
                    })
                })?;
                if self.count {
                    if prefixes {
                        write!(out, "{}:", file.display())?;
                    }
                    writeln!(out, "{count}")?;
                }
                Ok(!self.quiet || !selected)
            });
            match result {
                Ok(false) => break,
                Ok(true) => {}
                Err(err) if err.kind() == io::ErrorKind::BrokenPipe => return ExitCode::SUCCESS,
                Err(err) => {
                    eprintln!("grep: {}: {err}", path.display());
                    error = true;
                }
            }
        }
        match out.flush() {
            Ok(()) if error => ExitCode::from(2),
            Ok(()) if !selected => ExitCode::from(1),
            Ok(()) => ExitCode::SUCCESS,
            Err(err) if err.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("grep: stdout: {err}");
                ExitCode::from(2)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Projection {
    Field(usize),
    RecordNumber,
    FieldCount,
}

fn projection(program: &str) -> Result<Vec<Projection>, &'static str> {
    let body = program
        .trim()
        .strip_prefix('{')
        .and_then(|p| p.strip_suffix('}'))
        .ok_or("expected an awk field projection, e.g. '{print $2}'")?
        .trim();
    let body = body
        .strip_prefix("print")
        .filter(|body| body.is_empty() || body.starts_with(char::is_whitespace))
        .ok_or("only print projections are supported")?
        .trim()
        .trim_end_matches(';')
        .trim();
    if body.is_empty() {
        return Ok(vec![Projection::Field(0)]);
    }
    body.split(',')
        .map(|part| match part.trim() {
            "NR" => Ok(Projection::RecordNumber),
            "NF" => Ok(Projection::FieldCount),
            field => field
                .strip_prefix('$')
                .and_then(|field| field.parse().ok())
                .map(Projection::Field)
                .ok_or("print accepts $0, $N, NR or NF separated by commas"),
        })
        .collect()
}

fn fields<'a>(record: &'a str, separator: &'a str) -> impl Iterator<Item = &'a str> {
    let whitespace = separator == " ";
    let split = record.split(if whitespace { "" } else { separator });
    let spaces = record.split([' ', '\t']).filter(|field| !field.is_empty());
    // Either iterator is empty at runtime. chain avoids a boxed iterator.
    spaces
        .take(if whitespace { usize::MAX } else { 0 })
        .chain(split.take(if whitespace || record.is_empty() {
            0
        } else {
            usize::MAX
        }))
}

fn write_record(
    out: &mut impl Write,
    record: &str,
    number: usize,
    separator: &str,
    projections: &[Projection],
) -> io::Result<()> {
    if let [Projection::Field(0)] = projections {
        out.write_all(record.as_bytes())?;
    } else if let [Projection::Field(field)] = projections {
        let field = fields(record, separator).nth(field - 1).unwrap_or_default();
        out.write_all(field.as_bytes())?;
    } else {
        let fields: Vec<_> = fields(record, separator).collect();
        for (i, part) in projections.iter().enumerate() {
            if i != 0 {
                out.write_all(b" ")?;
            }
            match *part {
                Projection::Field(0) => out.write_all(record.as_bytes())?,
                Projection::Field(field) => out.write_all(
                    fields
                        .get(field - 1)
                        .copied()
                        .unwrap_or_default()
                        .as_bytes(),
                )?,
                Projection::FieldCount => write!(out, "{}", fields.len())?,
                Projection::RecordNumber => write!(out, "{number}")?,
            }
        }
    }
    out.write_all(b"\n")
}

impl Awk {
    pub fn run(self) -> ExitCode {
        let projections = match projection(&self.program) {
            Ok(projections) => projections,
            Err(err) => {
                eprintln!("awk: {err}");
                return ExitCode::from(2);
            }
        };
        if self.separator.is_empty() || self.separator.contains('\n') {
            eprintln!("awk: expected nonempty literal separator without a newline");
            return ExitCode::from(2);
        }
        let stdin = io::stdin();
        let mut out = BufWriter::with_capacity(BLOCK_SIZE, io::stdout().lock());
        let mut number = 0;
        for path in default_stdin(self.files) {
            let result = open_records(&path, &stdin, |reader| {
                each_record(reader, |record, _| {
                    number += 1;
                    let text = std::str::from_utf8(record)
                        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
                    write_record(&mut out, text, number, &self.separator, &projections)?;
                    Ok(true)
                })
            });
            if let Err(err) = result {
                if err.kind() == io::ErrorKind::BrokenPipe {
                    return ExitCode::SUCCESS;
                }
                eprintln!("awk: {}: {err}", path.display());
                return ExitCode::from(2);
            }
        }
        match out.flush() {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) if err.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("awk: stdout: {err}");
                ExitCode::from(2)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_handles_chunk_boundaries_and_unterminated_last_line() {
        let bytes = b"miss\r\nchar WARN\r\nWARN WARN\nno\nends WARN";
        let finder = memmem::Finder::new("WARN");
        for capacity in 1..24 {
            let mut reader = BufReader::with_capacity(capacity, bytes.as_slice());
            let mut matches = Vec::new();
            each_literal_match(&mut reader, &finder, |record, _| {
                matches.push(record.to_vec());
                Ok(true)
            })
            .unwrap();
            assert_eq!(
                matches,
                vec![
                    b"char WARN".to_vec(),
                    b"WARN WARN".to_vec(),
                    b"ends WARN".to_vec()
                ],
                "{capacity}"
            );
            let mut reader = BufReader::with_capacity(capacity, bytes.as_slice());
            let mut records = Vec::new();
            each_record(&mut reader, |record, number| {
                records.push((record.to_vec(), number));
                Ok(true)
            })
            .unwrap();
            assert_eq!(
                records.last(),
                Some(&(b"ends WARN".to_vec(), 5)),
                "{capacity}"
            );
        }
    }

    #[test]
    fn awk_record_fields() {
        let mut out = Vec::new();
        let projections = projection("{print NR, NF, $2, $4}").unwrap();
        write_record(&mut out, " a\t b  c ", 17, " ", &projections).unwrap();
        assert_eq!(out, b"17 3 b \n");
        let mut out = Vec::new();
        write_record(&mut out, "a,,c", 1, ",", &projection("{print $2}").unwrap()).unwrap();
        assert_eq!(out, b"\n");
        assert!(projection("BEGIN {print system(\"echo no\")}").is_err());
    }
}
