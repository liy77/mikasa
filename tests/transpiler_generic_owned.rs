//! Generic vector aliases must retain both Rust type arguments and moves.
#![forbid(unsafe_code)]
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
};

const SOURCE: &str = include_str!("../examples/mikasa/generic_owned_vectors.mika");

struct Project(PathBuf);

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn transpile_and_run(source: &str, label: &str) -> (String, Output) {
    transpile_and_run_with_module(source, label, None)
}

fn transpile_and_run_with_module(
    source: &str,
    label: &str,
    module: Option<(&str, &str)>,
) -> (String, Output) {
    let root = std::env::temp_dir().join(format!(
        "mikasa-owned-generic-{label}-{}",
        std::process::id()
    ));
    fs::create_dir(&root).unwrap();
    let project = Project(root);
    fs::write(
        project.0.join("properties.kson"),
        "name = 'mikasa_owned_generic'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();
    fs::write(project.0.join("main.mika"), source).unwrap();
    if let Some((name, source)) = module {
        fs::write(project.0.join(name), source).unwrap();
    }
    let compiler = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .args(["build", "--backend", "rust", "main.mika"])
        .current_dir(&project.0)
        .env_remove("CARGO_BUILD_TARGET")
        .env_remove("CFORGE_TARGET")
        .env("CARGO_NET_OFFLINE", "true")
        .output()
        .unwrap();
    assert!(compiler.status.success(), "{compiler:?}");
    let generated = fs::read_to_string(project.0.join("dist/rust/src/main.rs")).unwrap();
    let result = Command::new("cargo")
        .args(["run", "--offline", "--quiet"])
        .current_dir(project.0.join("dist/rust"))
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_TARGET_DIR", project.0.join("artifacts"))
        .output()
        .unwrap();
    (generated, result)
}

#[test]
fn mutable_generic_vector_and_tuple_annotations_generate_valid_rust() {
    let (generated, result) = transpile_and_run(SOURCE, "positive");
    assert!(generated.contains("Buffer<i64>"), "{generated}");
    assert!(generated.contains("Table<i64>"), "{generated}");
    assert!(result.status.success(), "{result:?}");
    assert_eq!(
        String::from_utf8(result.stdout)
            .unwrap()
            .replace("\r\n", "\n"),
        "42\ntrue\n"
    );
}

#[test]
fn generated_rust_does_not_hide_the_generic_vector_move_with_a_clone() {
    let source = SOURCE.replace("    mut flags:", "    println(ints.len())\n    mut flags:");
    let (generated, result) = transpile_and_run(&source, "moved");
    assert!(!result.status.success(), "{generated}\n{result:?}");
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("moved value"),
        "{result:?}"
    );
}

#[test]
fn pair_vector_type_arguments_roundtrip_through_rust() {
    let source = include_str!("../examples/mikasa/generic_pair_vectors.mika");
    let (generated, result) = transpile_and_run(source, "pair-vector");
    assert!(result.status.success(), "{generated}\n{result:?}");
    assert_eq!(
        String::from_utf8(result.stdout)
            .unwrap()
            .replace("\r\n", "\n"),
        "42\ntrue\nfalse\n7\n12\ntrue\nfalse\n"
    );
}

#[test]
fn utf8_and_typed_map_methods_roundtrip_through_rust() {
    let (_, result) =
        transpile_and_run(include_str!("../examples/mikasa/utf8-map.mika"), "utf8-map");
    assert!(result.status.success(), "{result:?}");
    assert_eq!(
        String::from_utf8(result.stdout)
            .unwrap()
            .replace("\r\n", "\n"),
        "6 0 240 -1\n12 9 240\n-1 -1 -1\ntrue true\ntrue 1 false\nfalse true\n-41\n"
    );
}

#[test]
fn owned_utf8_buffer_generated_rust_matches_checked_backends() {
    let (_, result) = transpile_and_run(
        concat!(
            include_str!("../std/utf8.mika"),
            "\n",
            include_str!("fixtures/utf8_buffer_main.mika")
        ),
        "utf8-buffer",
    );
    assert!(result.status.success(), "{result:?}");
    assert_eq!(
        String::from_utf8(result.stdout)
            .unwrap()
            .replace("\r\n", "\n"),
        include_str!("fixtures/utf8_buffer.expected").replace("\r\n", "\n")
    );
}

#[test]
fn utf8_validation_and_append_report_the_same_result_in_transpiled_rust() {
    let (_, result) = transpile_and_run_with_module(
        concat!(
            "import(\"utf8.mika\")\n",
            include_str!("fixtures/utf8_validation_main.mika")
        ),
        "utf8-validation",
        Some(("utf8.mika", include_str!("../std/utf8.mika"))),
    );
    assert!(result.status.success(), "{result:?}");
    assert_eq!(
        String::from_utf8(result.stdout)
            .unwrap()
            .replace("\r\n", "\n"),
        include_str!("fixtures/utf8_validation.expected").replace("\r\n", "\n")
    );
}

#[test]
fn portable_data_source_matches_rust_for_the_same_text_csv_and_paths() {
    let (_, result) = transpile_and_run_with_module(
        concat!(
            "import(\"portable_data.mika\")\n",
            include_str!("fixtures/portable_data_main.mika")
        ),
        "portable-data",
        Some((
            "portable_data.mika",
            include_str!("../std/portable_data.mika"),
        )),
    );
    assert!(result.status.success(), "{result:?}");
    assert_eq!(
        String::from_utf8(result.stdout)
            .unwrap()
            .replace("\r\n", "\n"),
        include_str!("fixtures/portable_data.expected").replace("\r\n", "\n")
    );
}

#[test]
fn portable_data_named_module_yields_the_same_rust_results() {
    let (generated, result) = transpile_and_run(
        concat!(
            "import { portable_scalar_count, portable_csv_row_count, portable_relative_segments } from @portable_data\n",
            include_str!("fixtures/portable_data_main.mika")
        ),
        "portable-data-named",
    );
    assert!(result.status.success(), "{generated}\n{result:?}");
    assert_eq!(
        String::from_utf8(result.stdout)
            .unwrap()
            .replace("\r\n", "\n"),
        include_str!("fixtures/portable_data.expected").replace("\r\n", "\n")
    );
}

#[test]
fn owned_vector_result_and_portable_utf8_match_checked_native() {
    let (_, output) = transpile_and_run(
        include_str!("fixtures/owned_vector_result.mika"),
        "owned-vector-result",
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stdout)
            .unwrap()
            .replace("\r\n", "\n"),
        include_str!("fixtures/owned_vector_result.expected").replace("\r\n", "\n")
    );
}
