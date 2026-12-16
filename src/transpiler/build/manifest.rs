//! Generate the Cargo manifest for transpiled Mikasa sources.

use std::{fs, path};

use crate::transpiler::{
    cache,
    diagnostics::pretty,
    packages::{kson, properties},
};
use crate::vprint;

pub fn get_toml_package_name(build_dir: &path::Path) -> String {
    let toml = fs::read(build_dir.join("Cargo.toml")).unwrap();
    let toml = String::from_utf8(toml).unwrap();

    let name = toml.split("name = \"").collect::<Vec<&str>>()[1]
        .split("\"")
        .collect::<Vec<&str>>()[0];

    name.to_string()
}

pub fn get_toml_package_version(build_dir: &path::Path) -> String {
    let toml = fs::read(build_dir.join("Cargo.toml")).unwrap();
    let toml = String::from_utf8(toml).unwrap();

    let version = toml.split("version = \"").collect::<Vec<&str>>()[1]
        .split("\"")
        .collect::<Vec<&str>>()[0];

    version.to_string()
}

/// Parse `name`, `name@version`, or `name@version+feat1+feat2` into
/// `(name, version, features)`.
fn parse_dep_spec(dep: &str) -> (&str, &str, Vec<String>) {
    match dep.split_once('@') {
        Some((n, rest)) => {
            let mut parts = rest.split('+');
            let version = parts.next().unwrap_or("latest");
            let features: Vec<String> = parts.map(|s| s.to_string()).collect();
            (n, version, features)
        }
        None => (dep, "latest", Vec::new()),
    }
}

async fn merge_detected_dependencies(props: &mut properties::Properties<'_>, specs: &[String]) {
    // Explicit source paths take precedence over heuristic registry guesses.
    for (name, path) in specs.iter().filter_map(|s| s.split_once("=path:")) {
        if let Err(e) = props.try_add_path_dependency(name, path) {
            pretty::fail(&e);
            std::process::exit(1);
        }
    }
    for spec in specs.iter().filter(|s| !s.contains("=path:")) {
        let (name, version, features) = parse_dep_spec(spec);
        props
            .add_dependency_with_features(name, version, features)
            .await;
    }
}

pub async fn generate_toml(extra_dependencies: Vec<String>, output: &path::Path) {
    let properties = kson::read_properties(
        std::env::current_dir()
            .unwrap()
            .join("properties.kson")
            .to_str()
            .unwrap(),
    );
    let toml: String;

    vprint!("🔍 Debug: properties.0 (is_toml): {}", properties.0);
    vprint!(
        "🔍 Debug: properties.1 JSON: {}",
        serde_json::to_string_pretty(&properties.1)
            .unwrap_or_else(|_| "Failed to serialize".to_string())
    );

    if properties.0 {
        println!("⚠️  Warning: Detected Cargo.toml file. Mikasa uses properties.kson as the main configuration file. Please migrate your configuration to properties.kson. See https://mikasa.org/docs/cforge/properties for more information.");
        let mut properties_obj = properties::Properties::from_toml(&properties.1).await;

        // Add extra detected dependencies. A `name@version` spec pins the
        // version (std modules target a specific crate API, e.g. `ureq@2`);
        // a bare name resolves to the latest.
        merge_detected_dependencies(&mut properties_obj, &extra_dependencies).await;

        toml = properties_obj.to_toml();
        vprint!("Using Cargo.toml for configuration");
    } else {
        let mut properties_obj = properties::Properties::from_kson(&properties.1).await;

        // Add extra detected dependencies. A `name@version` spec pins the
        // version (std modules target a specific crate API, e.g. `ureq@2`);
        // a bare name resolves to the latest.
        merge_detected_dependencies(&mut properties_obj, &extra_dependencies).await;

        toml = properties_obj.to_toml();
        vprint!("Using properties.kson for configuration");
    }

    cache::write_if_changed(output.join("rust/Cargo.toml"), &toml).unwrap();
    vprint!("📦 Cargo.toml generated")
}
