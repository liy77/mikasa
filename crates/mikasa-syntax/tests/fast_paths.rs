#![forbid(unsafe_code)]

use mikasa_syntax::{
    ast,
    config::{filter_source, ConfigTarget},
    program::{self, Item},
    tokenizer::{kind::TokenKind, tokenizer::Tokenizer},
};

#[test]
fn consuming_stream_and_shared_parsers_keep_tokens_spans_and_diagnostics() {
    for source in [
        "",
        "  // comment\r\nfunc int café(x: int) { return x + 1 }\r\n",
        "#[derive(Clone)]\nstruct Foo { value: string }\n",
        "func main() { println(\"Olá, $nome\") }\n",
        "func main() { mut p = Point { x: 2, y: 3 }\n p.x / 2 }",
        "func broken( { if (",
        "func raw() { println(r#\"🌊\n/* kept */ \n\"#) }\n",
    ] {
        let mut retained = Tokenizer::new(source.to_owned());
        let original = retained.tokenize();
        let (tokens, errors) = Tokenizer::new(source.to_owned()).into_parts();
        assert_eq!(errors, retained.errors, "{source}");
        assert_eq!(tokens, original, "{source}");
        assert_eq!(
            format!("{:?}", ast::parse_tokenized(source, tokens.clone())),
            format!("{:?}", ast::parse(source)),
            "{source}"
        );
        assert_eq!(
            format!("{:?}", program::parse_tokenized(source, tokens)),
            format!("{:?}", program::parse_program(source)),
            "{source}"
        );
    }
}

#[test]
fn compact_parameters_keep_the_first_character_and_utf8_boundaries() {
    let source = "#[config(unix)]\nfunc soma(x:int, árvore:Árvore, z: int) { return x + z }";
    let stream = Tokenizer::source_tokens(source).collect::<Vec<_>>();
    assert!(stream.iter().all(|(_, r)| source.get(r.clone()).is_some()));
    assert_eq!(
        stream
            .iter()
            .filter(|(t, _)| t.kind == TokenKind::ParamType)
            .map(|(_, r)| &source[r.clone()])
            .collect::<Vec<_>>(),
        ["int", "Árvore", "int"]
    );
    let spaced = source
        .replace("x:int", "x: int")
        .replace("árvore:Árvore", "árvore: Árvore");
    let params = |text: &str| {
        let target = ConfigTarget::new("linux", "x86_64", "unix", "native");
        let filtered = filter_source(text, target).unwrap();
        let p = program::parse_program(&filtered);
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        let Some(Item::Function { params, .. }) = p.items.into_iter().next() else {
            panic!("missing function");
        };
        params
            .into_iter()
            .map(|p| (p.name, p.ty))
            .collect::<Vec<_>>()
    };
    assert_eq!(params(source), params(&spaced));
}

#[test]
fn long_logical_lines_keep_attributes_literals_and_raw_ranges() {
    let repeated = "x = x / 2.0; ".repeat(6000);
    let source = format!(
        "\u{feff}/* café 🧪 */\r\n#[config(\r\nunix\r\n)]\r\n#[doc = \"a ] b\"]\r\nfunc run() {{ {repeated}println(r#\"a\n🌊\n/* raw */\"#) }}\r\n#[config(windows)] func absent() {{}}\r\n"
    );
    let target = ConfigTarget::new("linux", "x86_64", "unix", "native");
    let filtered = filter_source(&source, target).unwrap();
    assert_eq!(filtered.len(), source.len());
    assert_eq!(filtered.find("func run"), source.find("func run"));
    assert!(filtered.contains("#[doc = \"a ] b\"]"));
    assert!(!filtered.contains("func absent"));
    let mut decimals = 0;
    for (token, range) in Tokenizer::source_tokens(&filtered) {
        let raw = &filtered[range];
        if token.kind == TokenKind::Number {
            assert_eq!(raw, "2.0");
            decimals += 1;
        }
    }
    assert_eq!(decimals, 6000);
}

#[test]
fn separated_signs_are_not_postfix_decrement() {
    use mikasa_syntax::expr::{self, BinOp, ExprKind, Stmt};

    for source in ["x - -17", "x - /* keep separate */ -17", "x - -\n17"] {
        let (expression, errors) = expr::parse_expr(source);
        assert!(errors.is_empty(), "{source:?}: {errors:?}");
        assert!(
            matches!(
                expression.unwrap().kind,
                ExprKind::Binary { op: BinOp::Sub, .. }
            ),
            "{source:?}"
        );
    }
    let (block, errors) = expr::parse_stmts("x--\nx");
    assert!(errors.is_empty(), "{errors:?}");
    assert!(matches!(
        &block.stmts[..],
        [Stmt::IncDec { inc: false, .. }]
    ));
}
