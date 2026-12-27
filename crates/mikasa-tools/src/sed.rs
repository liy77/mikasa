use regex::bytes::{Regex, RegexBuilder};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::{fs::File, path::PathBuf, process::ExitCode};

#[derive(clap::Args)]
pub struct Sed {
    /// Suppress automatic output.
    #[arg(short = 'n', long)]
    quiet: bool,
    /// s/pattern/replacement/[gi], or p or d after /pattern/, N, N,M, N,$ or /from/,/to/
    script: String,
    files: Vec<PathBuf>,
}

enum Edit {
    Substitute(Regex, String, bool),
    Select(Regex, bool),
    Lines(Address, Option<Address>, bool),
}

/// Where a range starts or ends.
enum Address {
    Line(usize),
    Last,
    Match(Regex),
}

impl Address {
    fn parse(script: &str) -> Result<(Self, &str), String> {
        if let Some(rest) = script.strip_prefix('$') {
            return Ok((Self::Last, rest));
        }
        if let Some(rest) = script.strip_prefix('/') {
            let mut chars = rest.chars();
            let pattern = field(&mut chars, '/')?;
            if pattern.is_empty() {
                return Err("empty pattern".into());
            }
            let regex = Regex::new(&pattern).map_err(|e| e.to_string())?;
            return Ok((Self::Match(regex), chars.as_str()));
        }
        let end = script
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(script.len());
        match script[..end].parse() {
            Ok(n) if n > 0 => Ok((Self::Line(n), &script[end..])),
            _ => Err("expected a line number, $ or /pattern/".into()),
        }
    }
    /// `last` is only right when a range needs it: finding the end reads one line ahead.
    fn at(&self, number: usize, last: bool, body: &[u8]) -> bool {
        match self {
            Self::Line(n) => *n == number,
            Self::Last => last,
            Self::Match(regex) => regex.is_match(body),
        }
    }
}

fn field(chars: &mut std::str::Chars<'_>, delimiter: char) -> Result<String, String> {
    let mut result = String::new();
    while let Some(ch) = chars.next() {
        if ch == delimiter {
            return Ok(result);
        }
        if ch == '\\' {
            let next = chars.next().ok_or("incomplete escape")?;
            if next != delimiter {
                result.push('\\');
            }
            result.push(next);
        } else {
            result.push(ch);
        }
    }
    Err("missing closing delimiter".into())
}

impl Edit {
    fn parse(script: &str) -> Result<Self, String> {
        let mut chars = script.chars();
        let first = chars.next().ok_or("empty script")?;
        if first.is_ascii_digit() || matches!(first, '$' | '/') {
            let (from, rest) = Address::parse(script)?;
            let (to, rest) = match rest.strip_prefix(',') {
                Some(rest) => {
                    let (to, rest) = Address::parse(rest)?;
                    (Some(to), rest)
                }
                None => (None, rest),
            };
            let print = match rest {
                "p" => true,
                "d" => false,
                _ => return Err("expected p or d".into()),
            };
            return Ok(match (from, to) {
                (Address::Match(regex), None) => Self::Select(regex, print),
                (from, to) => Self::Lines(from, to, print),
            });
        }
        let delimiter = match first {
            's' => chars.next().ok_or("missing delimiter")?,
            _ => return Err("expected substitution, print or delete".into()),
        };
        if matches!(delimiter, '\\' | '\n' | '\r') {
            return Err("invalid delimiter".into());
        }
        let pattern = field(&mut chars, delimiter)?;
        if pattern.is_empty() {
            return Err("empty pattern".into());
        }
        let raw = field(&mut chars, delimiter)?;
        let flags = chars.as_str();
        if !matches!(flags, "" | "g" | "i" | "gi" | "ig") {
            return Err("unsupported flags".into());
        }
        let regex = RegexBuilder::new(&pattern)
            .case_insensitive(flags.contains('i'))
            .build()
            .map_err(|e| e.to_string())?;
        let mut replacement = String::new();
        let mut input = raw.chars();
        while let Some(ch) = input.next() {
            match ch {
                '&' => replacement.push_str("${0}"),
                '$' => replacement.push_str("$$"),
                '\\' => match input.next().ok_or("incomplete replacement")? {
                    n @ '1'..='9' => {
                        if n as usize - '0' as usize >= regex.captures_len() {
                            return Err("unknown capture".into());
                        }
                        replacement.push('$');
                        replacement.push_str(&format!("{{{n}}}"));
                    }
                    'n' => replacement.push('\n'),
                    't' => replacement.push('\t'),
                    '$' => replacement.push_str("$$"),
                    other => replacement.push(other),
                },
                _ => replacement.push(ch),
            }
        }
        Ok(Self::Substitute(regex, replacement, flags.contains('g')))
    }
    fn stream(&self, mut input: impl BufRead, out: &mut impl Write, quiet: bool) -> io::Result<()> {
        let mut line = Vec::new();
        let (mut number, mut inside) = (0, false);
        loop {
            line.clear();
            if input.read_until(b'\n', &mut line)? == 0 {
                return Ok(());
            }
            number += 1;
            let body = line
                .strip_suffix(b"\r\n")
                .or_else(|| line.strip_suffix(b"\n"))
                .unwrap_or(&line);
            match self {
                Self::Substitute(regex, replacement, global) if !quiet => {
                    let result =
                        regex.replacen(body, if *global { 0 } else { 1 }, replacement.as_bytes());
                    out.write_all(&result)?;
                    out.write_all(&line[body.len()..])?;
                }
                Self::Lines(from, to, print) => {
                    let last = (matches!(from, Address::Last) || matches!(to, Some(Address::Last)))
                        && input.fill_buf()?.is_empty();
                    let hit = if inside {
                        // A line number already behind closes the range on this line.
                        inside = match to {
                            Some(Address::Line(n)) => number < *n,
                            Some(to) => !to.at(number, last, body),
                            None => false,
                        };
                        true
                    } else {
                        let hit = from.at(number, last, body);
                        inside = hit
                            && match to {
                                Some(Address::Line(n)) => *n > number,
                                Some(Address::Last) => !last,
                                Some(Address::Match(_)) => true,
                                None => false,
                            };
                        hit
                    };
                    if hit {
                        if *print {
                            out.write_all(&line)?;
                        }
                    }
                    if !quiet && (*print || !hit) {
                        out.write_all(&line)?;
                    }
                    // Nothing after a printed range of numbers: do not read the rest.
                    let done = match (from, to) {
                        (Address::Line(n), None) => number >= *n,
                        (Address::Line(from), Some(Address::Line(to))) => {
                            number >= *from && number >= *to
                        }
                        _ => false,
                    };
                    if quiet && done {
                        return Ok(());
                    }
                }
                Self::Select(regex, print) => {
                    if regex.is_match(body) {
                        if !print {
                            continue;
                        }
                        out.write_all(&line)?;
                    }
                    if !quiet {
                        out.write_all(&line)?;
                    }
                }
                _ => {}
            }
        }
    }
}
impl Sed {
    pub fn run(self) -> ExitCode {
        let edit = match Edit::parse(&self.script) {
            Ok(edit) => edit,
            Err(e) => {
                eprintln!("sed: {e}");
                return ExitCode::from(2);
            }
        };
        let mut out = BufWriter::with_capacity(65536, io::stdout().lock());
        let result = (|| -> io::Result<()> {
            if self.files.is_empty() {
                edit.stream(io::stdin().lock(), &mut out, self.quiet)?;
            }
            for path in self.files {
                if path.as_os_str() == "-" {
                    edit.stream(io::stdin().lock(), &mut out, self.quiet)?;
                } else {
                    let file = File::open(&path).map_err(|e| {
                        io::Error::new(e.kind(), format!("{}: {e}", path.display()))
                    })?;
                    edit.stream(BufReader::with_capacity(65536, file), &mut out, self.quiet)?;
                }
            }
            out.flush()
        })();
        match result {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) if e.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("sed: {e}");
                ExitCode::from(1)
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streams_bytes_captures_and_original_endings() {
        for (script, quiet, input, expected) in [
            (
                r"s#(ab)#\1-&x#gi",
                false,
                &b"ABab\r\n\xff"[..],
                &b"AB-ABxab-abx\r\n\xff"[..],
            ),
            (r"/^skip/d", false, b"skip\nx", b"x"),
            (r"/ok/p", true, b"a\nok\n", b"ok\n"),
            (r"s/a/\&/g", false, b"a a", b"& &"),
            (r"s/abc/z/", false, b"abcabc", b"zabc"),
            (r"2,3p", true, b"a\nb\nc\nd\n", b"b\nc\n"),
            (r"2p", true, b"a\nb\nc\n", b"b\n"),
            (r"$p", true, b"a\nb\nc", b"c"),
            (r"2,$d", false, b"a\nb\nc\n", b"a\n"),
            (r"3,1p", true, b"a\nb\nc\nd\n", b"c\n"),
            (r"/b/,/c/p", true, b"a\nb\nx\nc\nd\nb\n", b"b\nx\nc\nb\n"),
            (r"2p", false, b"a\nb\n", b"a\nb\nb\n"),
        ] {
            let mut out = Vec::new();
            Edit::parse(script)
                .unwrap()
                .stream(input, &mut out, quiet)
                .unwrap();
            assert_eq!(out, expected);
        }
        for bad in ["s/foo", "s/a/b/x", "/x/q", "0p", "1,p", "2", r"s/a/\1/"] {
            assert!(Edit::parse(bad).is_err());
        }
    }
}
