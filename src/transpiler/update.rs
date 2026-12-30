//! `mikasa update` / `mikasa upgrade` — replace this install with the latest
//! GitHub release. Uses curl only — no cargo/rustc required.

use std::path::{Path, PathBuf};
use std::process::Command;

const REPO: &str = "liy77/mikasa";

pub fn run() -> i32 {
    // The versioned core belongs to a paired SDK. Never update it alone:
    // that would leave the frontend and compiler at different revisions.
    if std::env::current_exe()
        .ok()
        .and_then(|path| {
            path.file_stem()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .is_some_and(|name| name == "mikasa-core" || name.starts_with("mikasa-core-"))
    {
        eprintln!("mikasa: this paired SDK must be updated as a complete package; reinstall the matching SDK archive or run the source SDK installer");
        return 2;
    }
    let current = format!(
        "{} ({} {})",
        env!("CFORGE_VERSION"),
        env!("MIKASA_BUILD_DATE"),
        env!("GIT_COMMIT_HASH")
    );
    println!("mikasa {current}");
    println!("checking https://github.com/{REPO}/releases …");

    let body = match curl_get(&format!(
        "https://api.github.com/repos/{REPO}/releases?per_page=20"
    )) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("could not reach GitHub: {e}");
            return 1;
        }
    };
    let wanted = host_assets();
    let Some((tag, url)) = pick_release(&body, wanted) else {
        eprintln!("no Mikasa release for this platform yet.");
        match wanted.first() {
            Some(name) => eprintln!("looked for an asset named {name}"),
            None => eprintln!(
                "no prebuilt binary exists for {}-{}",
                std::env::consts::OS,
                std::env::consts::ARCH
            ),
        }
        return 1;
    };
    println!("release {tag}");
    println!("downloading {url}");

    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("could not find this binary: {e}");
            return 1;
        }
    };
    let tmp = exe.with_extension("new");
    if let Err(e) = curl_download(&url, &tmp) {
        eprintln!("download failed: {e}");
        let _ = std::fs::remove_file(&tmp);
        return 1;
    }
    if let Err(e) = swap_in(&tmp, &exe) {
        eprintln!("could not replace {}: {e}", exe.display());
        return 1;
    }
    // Keep `mikasa` and legacy `cforge` names in sync in the same bin dir.
    sync_twin_names(&exe);
    println!("updated {}", exe.display());
    println!("open a new terminal and run `mikasa -v`");
    0
}

/// After replacing `mikasa` (or legacy `cforge`), mirror the other name so
/// both commands stay on PATH without a second download.
fn sync_twin_names(exe: &Path) {
    let stem = exe
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let twin_name = if stem == "mikasa" {
        if cfg!(windows) {
            "cforge.exe"
        } else {
            "cforge"
        }
    } else if stem == "cforge" {
        if cfg!(windows) {
            "mikasa.exe"
        } else {
            "mikasa"
        }
    } else {
        return;
    };
    let twin = exe.with_file_name(twin_name);
    if twin == exe {
        return;
    }
    match std::fs::copy(exe, &twin) {
        Ok(_) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&twin, std::fs::Permissions::from_mode(0o755));
            }
            println!("also updated {}", twin.display());
        }
        Err(e) => eprintln!("note: could not sync {}: {e}", twin.display()),
    }
}

/// Release assets that hold the `mikasa` compiler for this host, best first.
/// Other assets (`astra-*`, `mikasa-tools-*`, `mikasa-lsp-*`) are different programs.
fn host_assets() -> &'static [&'static str] {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => &["mikasa-windows-x86_64.exe"],
        ("linux", "x86_64") => &["mikasa-linux-x86_64"],
        ("macos", "x86_64") => &["mikasa-macos-x86_64"],
        ("macos", "aarch64") => &["mikasa-macos-arm64", "mikasa-apple-aarch64"],
        _ => &[],
    }
}

/// Prefer a `nightly*` tag. Fall back to the first release that has one of
/// the wanted assets.
fn pick_release(json: &str, wanted: &[&str]) -> Option<(String, String)> {
    let releases: Vec<serde_json::Value> = serde_json::from_str(json).ok()?;
    let mut found = releases.iter().filter_map(|release| {
        if release["draft"].as_bool() == Some(true) {
            return None;
        }
        let tag = release["tag_name"].as_str()?;
        let assets = release["assets"].as_array()?;
        let url = wanted.iter().find_map(|name| {
            assets
                .iter()
                .find(|asset| asset["name"].as_str() == Some(*name))?["browser_download_url"]
                .as_str()
                .filter(|url| url.starts_with("https://"))
        })?;
        Some((tag.to_owned(), url.to_owned()))
    });
    let first = found.next()?;
    if first.0.starts_with("nightly") {
        return Some(first);
    }
    Some(
        found
            .find(|(tag, _)| tag.starts_with("nightly"))
            .unwrap_or(first),
    )
}

fn curl_get(url: &str) -> Result<String, String> {
    let out = Command::new("curl")
        .args([
            "-fsSL",
            "-H",
            "User-Agent: mikasa-update",
            "-H",
            "Accept: application/vnd.github+json",
            url,
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn curl_download(url: &str, dest: &Path) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let out = Command::new("curl")
        .args([
            "-fL",
            "--no-cache",
            "-H",
            "User-Agent: mikasa-update",
            "-H",
            "Accept: application/octet-stream",
            "-o",
        ])
        .arg(dest)
        .arg(url)
        .status()
        .map_err(|e| e.to_string())?;
    if !out.success() {
        return Err("curl exited with an error".into());
    }
    Ok(())
}

fn swap_in(downloaded: &Path, exe: &PathBuf) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(downloaded, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
        std::fs::rename(downloaded, exe).map_err(|e| e.to_string())?;
    }
    #[cfg(windows)]
    {
        let old = exe.with_extension("old");
        let _ = std::fs::remove_file(&old);
        std::fs::rename(exe, &old).map_err(|e| e.to_string())?;
        if let Err(e) = std::fs::rename(downloaded, exe) {
            let _ = std::fs::rename(&old, exe);
            return Err(e.to_string());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, names: &[&str]) -> serde_json::Value {
        let assets: Vec<_> = names
            .iter()
            .map(|name| {
                serde_json::json!({
                    "name": name,
                    "browser_download_url": format!("https://example.com/{tag}/{name}"),
                })
            })
            .collect();
        serde_json::json!({ "tag_name": tag, "assets": assets })
    }

    #[test]
    fn picks_the_compiler_among_all_assets() {
        let names = [
            "astra-apple-aarch64",
            "astra-windows-x86_64.exe",
            "mikasa-apple-aarch64",
            "mikasa-tools-windows-x86_64.exe",
            "mikasa-windows-x86_64.exe",
        ];
        let json = serde_json::json!([release("v1", &names), release("nightly-2", &names)]);
        let json = json.to_string();
        assert_eq!(
            pick_release(&json, &["mikasa-windows-x86_64.exe"]),
            Some((
                "nightly-2".into(),
                "https://example.com/nightly-2/mikasa-windows-x86_64.exe".into()
            ))
        );
        let mac = pick_release(&json, &["mikasa-macos-arm64", "mikasa-apple-aarch64"]);
        assert!(mac.unwrap().1.ends_with("/mikasa-apple-aarch64"));
        assert_eq!(pick_release(&json, &["mikasa-linux-x86_64"]), None);
        assert_eq!(pick_release("{}", &names), None);
    }

    #[test]
    fn every_host_asset_is_published_by_the_release_workflow() {
        let workflow = include_str!("../../.github/workflows/release.yml");
        for name in host_assets() {
            let suffix = name.trim_start_matches("mikasa-").trim_end_matches(".exe");
            assert!(
                workflow.contains(&format!("suffix: {suffix}")) || workflow.contains(name),
                "{name}"
            );
        }
    }
}
