use regex::bytes::{Regex, RegexBuilder};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::{fs::File, path::PathBuf, process::ExitCode};

#[derive(clap::Args)]
pub struct Sed {
    /// Suppress automatic output.
    #[arg(short = 'n', long)]
    quiet: bool,
    /// s/pattern/replacement/[gi], /pattern/d or /pattern/p
    script: String,
    files: Vec<PathBuf>,
}

enum Edit {
    Substitute(Regex, String, bool),
    Select(Regex, bool),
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
        let delimiter = match first {
            's' => chars.next().ok_or("missing delimiter")?,
            '/' => '/',
            _ => return Err("expected substitution, print or delete".into()),
        };
        if matches!(delimiter, '\\' | '\n' | '\r') {
            return Err("invalid delimiter".into());
        }
        let pattern = field(&mut chars, delimiter)?;
        if pattern.is_empty() {
            return Err("empty pattern".into());
        }
        if first == '/' {
            let print = match chars.as_str() {
                "p" => true,
                "d" => false,
                _ => return Err("expected p or d".into()),
            };
            return Ok(Self::Select(
                Regex::new(&pattern).map_err(|e| e.to_string())?,
                print,
            ));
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
        loop {
            line.clear();
            if input.read_until(b'\n', &mut line)? == 0 {
                return Ok(());
            }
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
        ] {
            let mut out = Vec::new();
            Edit::parse(script)
                .unwrap()
                .stream(input, &mut out, quiet)
                .unwrap();
            assert_eq!(out, expected);
        }
        for bad in ["s/foo", "s/a/b/x", "/x/q", r"s/a/\1/"] {
            assert!(Edit::parse(bad).is_err());
        }
    }
}
