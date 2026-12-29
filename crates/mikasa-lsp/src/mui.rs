//! MocidaUI markup written in `.mika` files is checked by `mui-lsp`.

/// The source with MocidaUI declarations blanked out, keeping every byte
/// offset. `None` when the file declares no `view` or `App`.
pub fn without_markup(source: &str) -> Option<String> {
    let mut blocks = Vec::new();
    let mut imports = Vec::new();
    let mut offset = 0;
    let mut skip_until = 0;
    if !source.contains("App") && !source.contains("view ") {
        return None;
    }
    let mut brackets: Option<Vec<(usize, usize)>> = None;
    for line in source.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        if start < skip_until || line.trim().is_empty() {
            continue;
        }
        let decl = line.trim_start();
        let decl = decl.strip_prefix("pub ").unwrap_or(decl);
        if declares_ui(decl) && depth_at(brackets.get_or_insert_with(|| depths(source)), start) == 0
        {
            skip_until = block_end(source, start);
            blocks.push(start..skip_until);
        } else if decl.starts_with("import ") && line.contains(".mui") && line.contains('"') {
            imports.push(start..offset);
        }
    }
    if blocks.is_empty() {
        return None;
    }
    let mut bytes = source.as_bytes().to_vec();
    for range in blocks.into_iter().chain(imports) {
        for byte in &mut bytes[range] {
            if !matches!(*byte, b'\n' | b'\r') {
                *byte = b' ';
            }
        }
    }
    String::from_utf8(bytes).ok()
}

/// The bracket depth in effect after each bracket.
fn depths(source: &str) -> Vec<(usize, usize)> {
    let bytes = source.as_bytes();
    let mut depths = Vec::new();
    let mut depth = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i = source[i + 2..]
                    .find("*/")
                    .map_or(bytes.len(), |end| i + 2 + end + 2);
                continue;
            }
            b'r' if i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_') => {
                let hashes = bytes[i + 1..].iter().take_while(|&&b| b == b'#').count();
                if bytes.get(i + 1 + hashes) == Some(&b'"') {
                    let body = i + 2 + hashes;
                    let close = format!("\"{}", "#".repeat(hashes));
                    i = source[body..]
                        .find(&close)
                        .map_or(bytes.len(), |end| body + end + close.len());
                    continue;
                }
            }
            b'"' => {
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    if bytes[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            b'\'' => {
                let rest = &source[i + 1..];
                let len = match rest.chars().next() {
                    Some('\\') => rest.get(2..).and_then(|r| r.find('\'')).map(|n| n + 2),
                    Some(c) => Some(c.len_utf8()),
                    None => None,
                };
                if let Some(len) = len.filter(|&len| rest.as_bytes().get(len) == Some(&b'\'')) {
                    i += len + 1;
                }
            }
            b'(' | b'[' | b'{' => {
                depth += 1;
                depths.push((i + 1, depth));
            }
            b')' | b']' | b'}' => {
                depth = depth.saturating_sub(1);
                depths.push((i + 1, depth));
            }
            _ => {}
        }
        i += 1;
    }
    depths
}

fn depth_at(depths: &[(usize, usize)], at: usize) -> usize {
    match depths.partition_point(|&(end, _)| end <= at) {
        0 => 0,
        i => depths[i - 1].1,
    }
}

fn declares_ui(line: &str) -> bool {
    let opens = |rest: &str, with: &[char]| rest.trim_start().starts_with(with);
    line.strip_prefix("App")
        .is_some_and(|rest| opens(rest, &['(', '{']))
        || line.strip_prefix("view ").is_some_and(|rest| {
            let name = rest
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .next()
                .unwrap_or("");
            name.starts_with(char::is_uppercase) && opens(&rest[name.len()..], &['(', '{', '<'])
        })
}

/// End of the braced body that follows a declaration at `start`.
fn block_end(source: &str, start: usize) -> usize {
    let bytes = source.as_bytes();
    let mut depth = 0usize;
    let mut parens = 0usize;
    let mut i = start;
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i = source[i + 2..]
                    .find("*/")
                    .map_or(bytes.len(), |end| i + 2 + end + 2);
                continue;
            }
            b'"' => {
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    if bytes[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            b'(' => parens += 1,
            b')' => parens = parens.saturating_sub(1),
            b'{' => depth += 1,
            b'}' if depth > 0 => {
                depth -= 1;
                if depth == 0 && parens == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    bytes.len()
}

#[cfg(test)]
mod tests {
    use super::without_markup;

    #[test]
    fn markup_is_blanked_and_code_is_kept() {
        let source = "import { Card } from \"./card.mui\"\nfunc int one() { return 1 }\nApp() {\n  background: #0d141f\n}\nview Main(title: string = \"{\") {\n  mut n = signal(\"olá }\")\n  Card() // }\n}\nfunc int two() { return 2 }\n";
        let masked = without_markup(source).unwrap();
        assert_eq!(masked.len(), source.len());
        assert!(masked.contains("func int one()"));
        assert!(masked.contains("func int two()"));
        for gone in ["card.mui", "App", "signal", "view", "olá"] {
            assert!(!masked.contains(gone), "{gone}");
        }
    }

    #[test]
    fn ordinary_code_is_untouched() {
        assert!(without_markup("func void main() {\n  view = 1\n}\nApproach = 2\n").is_none());
        assert!(without_markup("const APPS: &[App] = &[\n    App { web: true },\n]\n").is_none());
        let quoted = "const A = r#\"[\"#\nconst B = '{'\nconst C = \"(\" // [\nview Main() {\n}\n";
        assert!(!without_markup(quoted).unwrap().contains("view"));
    }
}
