use mui_syntax::format::format;
use std::path::{Path, PathBuf};

fn fmt(src: &str) -> String {
    let once = format(src).unwrap_or_else(|e| panic!("{e}\n{src}"));
    assert_eq!(format(&once).unwrap(), once, "not idempotent");
    once
}

#[test]
fn indents_and_spaces() {
    let src = "view Demo(){\nmut n=signal(0)\n\n\n\nStack(gap:4,width:Window.width/2){\nText(\"hi\",size:13,color:#548af7)\nButton(\"+\",onClick:{n+=1})\n}\n}";
    assert_eq!(
        fmt(src),
        "view Demo() {\n  mut n = signal(0)\n\n  Stack(gap: 4, width: Window.width / 2) {\n    Text(\"hi\", size: 13, color: #548af7)\n    Button(\"+\", onClick: { n += 1 })\n  }\n}\n"
    );
}

#[test]
fn breaks_long_property_lists() {
    let src = "view Demo() {\n  Stack(orientation: horizontal, gap: 0, align: center, background: #2b2d30, borderColor: #393b40, borderWidth: 1, height: 40, padding: 8) {\n    Text(\"x\")\n  }\n}\n";
    let out = fmt(src);
    assert!(
        out.contains("  Stack(\n    orientation: horizontal,\n"),
        "{out}"
    );
    assert!(out.contains("    padding: 8\n  ) {\n"), "{out}");
}

#[test]
fn keeps_properties_separated_by_line_breaks() {
    let src = "view Demo() {\n  Text(\"hi\"\n    size: 14\n    color: #ffffff)\n}\n";
    assert_eq!(
        fmt(src),
        "view Demo() {\n  Text(\n    \"hi\"\n    size: 14\n    color: #ffffff\n  )\n}\n"
    );
}

#[test]
fn keeps_code_after_comments_in_handlers() {
    let src = "view Demo() {\n  mut a = signal(0)\n  Action(onTick: {\n    // first\n    a = 1 // trailing\n    if a == 1 { a = 2 ; a = 3 }\n  })\n}\n";
    assert_eq!(fmt(src), src);
}

#[test]
fn keeps_comments_between_properties() {
    let src = "view Demo() {\n  Text( // head\n    \"hi\", // label\n    // size\n    size: 14 /* inline */\n    // end\n  )\n}\n";
    let out = fmt(src);
    for c in ["// head", "// label", "// size", "/* inline */", "// end"] {
        assert!(out.contains(c), "{out}");
    }
}

#[test]
fn keeps_literals_and_keywords() {
    let src = "import { Foo } from \"./foo.mui\"\n\nview Demo() {\n  Text(\"ação \\\"é\\\" ${n} // no\", anchor: top-left, x: ${n > 1 ? -2 : 3}, method: ease-in)\n  Input(onChange: { |v| a::b(v) })\n  Button(onClick: { println!(\"x\") })\n}\n";
    assert_eq!(fmt(src), src);
}

#[test]
fn keeps_windows_line_endings() {
    assert_eq!(
        fmt("view A() {\r\nText(\"a\")\r\n}\r\n"),
        "view A() {\r\n  Text(\"a\")\r\n}\r\n"
    );
    assert_eq!(fmt(""), "");
}

#[test]
fn refuses_unbalanced_source() {
    assert_eq!(format("view A() {\n  Text(\"a\")\n").unwrap_err().line, 1);
    assert_eq!(format("view A() {\n}\n}\n").unwrap_err().line, 3);
    assert!(format("view A() {\n  Text(\"a)\n}\n").is_err());
    assert!(format("/* open").is_err());
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, out);
        } else if matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("mui" | "crm" | "mika")
        ) {
            out.push(path);
        }
    }
}

#[test]
fn formats_every_example() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/mui");
    let mut files = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/toolbar.mui")];
    collect(&root, &mut files);
    assert!(files.len() > 5);
    for file in files {
        let src = std::fs::read_to_string(&file).unwrap();
        let out = format(&src).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        assert_eq!(format(&out).unwrap(), out, "{}", file.display());
        let (a, b) = (mui_syntax::parse(&src), mui_syntax::parse(&out));
        assert_eq!(a.views.len(), b.views.len(), "{}", file.display());
    }
}
