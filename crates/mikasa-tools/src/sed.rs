use regex::bytes::{Regex, RegexBuilder};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    process::ExitCode,
};

#[derive(clap::Args)]
pub struct Sed {
    /// Suppress automatic output.
    #[arg(short = 'n', long)]
    quiet: bool,
    /// Accepted for GNU sed scripts; patterns are always extended regex.
    #[arg(short = 'E', long, short_alias = 'r')]
    regexp_extended: bool,
    /// Write the result back to each file instead of the output.
    #[arg(short = 'i', long, requires = "files")]
    in_place: bool,
    /// s/pattern/replacement/[gi], or p or d after /pattern/, N, N,M, N,$ or /from/,/to/;
    /// several, one after the other, with ; or a new line between them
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

/// A basic regex, where `( ) { } + ? |` are operators only after a backslash.
fn basic(pattern: &str) -> String {
    let mut out = String::with_capacity(pattern.len());
    let mut chars = pattern.chars();
    let mut class = false;
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => match chars.next() {
                Some(next @ ('(' | ')' | '{' | '}' | '+' | '?' | '|')) => out.push(next),
                Some(next) => out.extend(['\\', next]),
                None => out.push('\\'),
            },
            '(' | ')' | '{' | '}' | '+' | '?' | '|' if !class => out.extend(['\\', ch]),
            _ => {
                class = match ch {
                    '[' => true,
                    ']' => false,
                    _ => class,
                };
                out.push(ch);
            }
        }
    }
    out
}

/// Patterns are read as extended; one that only makes sense as basic (it does
/// not compile, or lacks the groups the replacement names) is read as basic.
fn compile(pattern: &str, ignore_case: bool, groups: usize) -> Result<Regex, String> {
    let build = |pattern: &str| {
        RegexBuilder::new(pattern)
            .case_insensitive(ignore_case)
            .build()
    };
    let extended = build(pattern);
    if !matches!(&extended, Ok(regex) if regex.captures_len() > groups) {
        if let Ok(regex) = build(&basic(pattern)) {
            if regex.captures_len() > groups || extended.is_err() {
                return Ok(regex);
            }
        }
    }
    extended.map_err(|e| e.to_string())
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
            let regex = compile(&pattern, false, 0)?;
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

/// Whether a line belongs to a range; `inside` goes from one line to the next.
fn in_range(
    from: &Address,
    to: &Option<Address>,
    inside: &mut bool,
    number: usize,
    last: bool,
    body: &[u8],
) -> bool {
    if *inside {
        // A line number already behind closes the range on this line.
        *inside = match to {
            Some(Address::Line(n)) => number < *n,
            Some(to) => !to.at(number, last, body),
            None => false,
        };
        return true;
    }
    let hit = from.at(number, last, body);
    *inside = hit
        && match to {
            Some(Address::Line(n)) => *n > number,
            Some(Address::Last) => !last,
            Some(Address::Match(_)) => true,
            None => false,
        };
    hit
}

/// Commands that run one after the other on each line.
struct Script(Vec<Edit>);

impl Script {
    fn parse(script: &str) -> Result<Self, String> {
        let between = |c: char| c == ';' || c.is_whitespace();
        let mut edits = Vec::new();
        let mut rest = script.trim_start();
        loop {
            let (edit, after) = Edit::parse(rest)?;
            edits.push(edit);
            let next = after.trim_start_matches(between);
            if next.is_empty() {
                return Ok(Self(edits));
            }
            if !after[..after.len() - next.len()].contains([';', '\n']) {
                return Err("expected ; between two commands".into());
            }
            rest = next;
        }
    }

    fn stream(&self, mut input: impl BufRead, out: &mut impl Write, quiet: bool) -> io::Result<()> {
        if let [only] = self.0.as_slice() {
            return only.stream(input, out, quiet);
        }
        let mut line = Vec::new();
        let mut inside = vec![false; self.0.len()];
        let mut number = 0;
        'lines: loop {
            line.clear();
            if input.read_until(b'\n', &mut line)? == 0 {
                return Ok(());
            }
            number += 1;
            let ends = if line.ends_with(b"\r\n") {
                2
            } else {
                usize::from(line.ends_with(b"\n"))
            };
            let ending = line.split_off(line.len() - ends);
            for (edit, inside) in self.0.iter().zip(&mut inside) {
                let (hit, print) = match edit {
                    Edit::Substitute(regex, replacement, global) => {
                        let limit = if *global { 0 } else { 1 };
                        if let std::borrow::Cow::Owned(new) =
                            regex.replacen(&line, limit, replacement.as_bytes())
                        {
                            line = new;
                        }
                        continue;
                    }
                    Edit::Select(regex, print) => (regex.is_match(&line), print),
                    Edit::Lines(from, to, print) => {
                        let last = (matches!(from, Address::Last)
                            || matches!(to, Some(Address::Last)))
                            && input.fill_buf()?.is_empty();
                        (in_range(from, to, inside, number, last, &line), print)
                    }
                };
                if hit && !print {
                    continue 'lines;
                }
                if hit {
                    out.write_all(&line)?;
                    out.write_all(&ending)?;
                }
            }
            if !quiet {
                out.write_all(&line)?;
                out.write_all(&ending)?;
            }
        }
    }
}

impl Edit {
    /// The first command, and what comes after it.
    fn parse(script: &str) -> Result<(Self, &str), String> {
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
            let print = match rest.as_bytes().first() {
                Some(b'p') => true,
                Some(b'd') => false,
                _ => return Err("expected p or d".into()),
            };
            let edit = match (from, to) {
                (Address::Match(regex), None) => Self::Select(regex, print),
                (from, to) => Self::Lines(from, to, print),
            };
            return Ok((edit, &rest[1..]));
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
        let rest = chars.as_str();
        let end = rest
            .find(|c: char| c == ';' || c.is_whitespace())
            .unwrap_or(rest.len());
        let (flags, rest) = rest.split_at(end);
        if !matches!(flags, "" | "g" | "i" | "gi" | "ig") {
            return Err("unsupported flags".into());
        }
        // The highest \1..\9 the replacement names.
        let mut named = raw.chars();
        let mut groups = 0;
        while let Some(ch) = named.next() {
            if ch == '\\' {
                let digit = named.next().and_then(|n| n.to_digit(10));
                groups = groups.max(digit.unwrap_or(0) as usize);
            }
        }
        let regex = compile(&pattern, flags.contains('i'), groups)?;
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
        let edit = Self::Substitute(regex, replacement, flags.contains('g'));
        Ok((edit, rest))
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
                    let hit = in_range(from, to, &mut inside, number, last, body);
                    if hit && *print {
                        out.write_all(&line)?;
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
/// Edits a file by way of another one beside it, so a failure leaves the original whole.
fn rewrite(edit: &Script, path: &Path, quiet: bool) -> io::Result<()> {
    // A link keeps pointing to the file it names.
    let path = fs::canonicalize(path)?;
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{}.sed", std::process::id()));
    let beside = path.with_file_name(name);
    let result = (|| {
        let input = File::open(&path)?;
        let rights = input.metadata()?.permissions();
        let new = File::options().write(true).create_new(true).open(&beside)?;
        let mut out = BufWriter::with_capacity(65536, new);
        edit.stream(BufReader::with_capacity(65536, input), &mut out, quiet)?;
        out.into_inner().map_err(|e| e.into_error())?;
        fs::set_permissions(&beside, rights)?;
        fs::rename(&beside, &path)
    })();
    if result
        .as_ref()
        .is_err_and(|e: &io::Error| e.kind() != io::ErrorKind::AlreadyExists)
    {
        let _ = fs::remove_file(&beside);
    }
    result
}
impl Sed {
    pub fn run(self) -> ExitCode {
        let edit = match Script::parse(&self.script) {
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
                if self.in_place {
                    rewrite(&edit, &path, self.quiet).map_err(|e| {
                        io::Error::new(e.kind(), format!("{}: {e}", path.display()))
                    })?;
                } else if path.as_os_str() == "-" {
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
            (r"s/a/x;/; s/x/y/g;", false, b"a\r\nb", b"y;\r\nb"),
            ("1d;s/b/c/\n$p", false, b"a\nb\nb\n", b"c\nc\nc\n"),
            (r"2,3p;/b/d", true, b"a\nb\nc\nd\n", b"b\nc\n"),
            (r"s/a(b/X/;s/{c}/Y/", false, b"a(b{c}", b"XY"),
            (r"s/\(b\)/<\1>/", false, b"(b)", b"(<b>)"),
        ] {
            let mut out = Vec::new();
            Script::parse(script)
                .unwrap()
                .stream(input, &mut out, quiet)
                .unwrap();
            assert_eq!(out, expected);
        }
        // In place, with the line endings kept and nothing left beside the file.
        let dir = std::env::temp_dir().join(format!("mikasa-sed-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.txt");
        fs::write(&file, b"one\r\ntwo\none").unwrap();
        rewrite(&Script::parse("s/one/1/").unwrap(), &file, false).unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"1\r\ntwo\n1");
        rewrite(&Script::parse("2d").unwrap(), &file, false).unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"1\r\n1");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        assert!(rewrite(&Script::parse("1d").unwrap(), &dir.join("none"), false).is_err());
        fs::remove_dir_all(&dir).unwrap();
        for bad in [
            "s/foo", "s/a/b/x", "/x/q", "0p", "1,p", "2", r"s/a/\1/", "2p 3p", "1d;x",
        ] {
            assert!(Script::parse(bad).is_err());
        }
    }
}
