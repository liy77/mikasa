//! Preserve the renderer settings for a project's explicitly selected host.
//! The manifest can configure that child, but cannot select the executable.
use std::{
    fs::File,
    io::Read,
    path::{Component, Path, PathBuf},
    process::Command,
};

const MAX_MANIFEST_BYTES: u64 = 64 * 1024;
const GRAPHICS_KEYS: &[&str] = &[
    "MOCIDA_MSAA",
    "MOCIDA_DEPTH_PREPASS",
    "MOCIDA_RESIDENT_GLASS",
    "MOCIDA_PREWARM_LOD",
    "MOCIDA_INDEX_STATIC",
    "MOCIDA_FRAME_PHASES",
    "MOCIDA_FOG_VOLUME",
    "MOCIDA_DLSS",
    "MOCIDA_SHARED_GPU",
    "MOCIDA_VSYNC",
    "MOCIDA_TARGET_FPS",
    "SDL_GPU_DRIVER",
];

fn in_project(root: &Path, relative: &str) -> Option<PathBuf> {
    let relative = Path::new(relative);
    if relative.as_os_str().is_empty()
        || !relative
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
    {
        return None;
    }
    let path = root.join(relative).canonicalize().ok()?;
    path.starts_with(root).then_some(path)
}

fn paired_environment(file: &Path, bin: &Path) -> Option<(PathBuf, serde_json::Value)> {
    let file = file.canonicalize().ok()?;
    let root = file.parent()?;
    let manifest = in_project(root, "mocidad.project")?;
    if !manifest.is_file() {
        return None;
    }

    let mut raw = Vec::new();
    File::open(manifest)
        .ok()?
        .take(MAX_MANIFEST_BYTES + 1)
        .read_to_end(&mut raw)
        .ok()?;
    if raw.len() as u64 > MAX_MANIFEST_BYTES {
        return None;
    }

    let project: serde_json::Value = serde_json::from_slice(&raw).ok()?;
    let entry = in_project(root, project["play_entry"].as_str()?)?;
    let runtime = &project["play_runtime"];
    let host = in_project(root, runtime[std::env::consts::OS].as_str()?)?;
    if entry != file || host != bin.canonicalize().ok()? {
        return None;
    }

    Some((root.to_path_buf(), runtime["env"].clone()))
}

pub(super) fn configure(cmd: &mut Command, file: &Path, bin: &Path) {
    let Some((root, env)) = paired_environment(file, bin) else {
        return;
    };

    for &key in GRAPHICS_KEYS {
        if let Some(value) = env[key].as_str() {
            if std::env::var_os(key).is_none() && !value.contains('\0') {
                cmd.env(key, value);
            }
        }
    }
    if let Some(dir) = env["MOCIDA_SHADER_DIR"].as_str() {
        if std::env::var_os("MOCIDA_SHADER_DIR").is_none() {
            if let Some(path) = in_project(&root, dir).filter(|path| path.is_dir()) {
                cmd.env("MOCIDA_SHADER_DIR", path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        sync::atomic::{AtomicUsize, Ordering},
    };

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let root = std::env::temp_dir().join(format!(
                "mikasa-gfx-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root).unwrap();
            let fixture = Self(root);
            fs::create_dir(fixture.0.join("shaders")).unwrap();
            for name in ["game.mika", "host", "other-host"] {
                fs::write(fixture.0.join(name), "").unwrap();
            }
            fixture
        }

        fn manifest(&self, entry: &str, host: &str, env: serde_json::Value) {
            fs::write(
                self.0.join("mocidad.project"),
                serde_json::json!({
                    "play_entry":entry,
                    "play_runtime":{(std::env::consts::OS):host,"env":env}
                })
                .to_string(),
            )
            .unwrap();
        }

        fn settings_for(&self, bin: &Path) -> Command {
            let mut command = Command::new(bin);
            configure(&mut command, &self.0.join("game.mika"), bin);
            command
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            for name in ["game.mika", "host", "other-host", "mocidad.project"] {
                let _ = fs::remove_file(self.0.join(name));
            }
            let _ = fs::remove_dir(self.0.join("shaders"));
            let _ = fs::remove_dir(&self.0);
        }
    }

    #[test]
    fn renderer_settings_only_follow_the_matching_host() {
        let fixture = Fixture::new();
        fixture.manifest(
            "./game.mika",
            "./host",
            serde_json::json!({
                "MOCIDA_SHADER_DIR":"shaders",
                "PATH":"ignore",
                "MOCIDA_SCRIPT":"ignore",
                "MOCIDA_DLSS":"balanced",
                "MOCIDA_FOG_VOLUME":"1",
                "MOCIDA_RESIDENT_GLASS":"1",
                "MOCIDA_DEPTH_PREPASS":"1",
                "MOCIDA_PREWARM_LOD":"1",
                "MOCIDA_INDEX_STATIC":"1",
                "MOCIDA_FRAME_PHASES":"1",
                "MOCIDA_MSAA":"invalid\u{0}"
            }),
        );
        let other = fixture.settings_for(&fixture.0.join("other-host"));
        assert_eq!(other.get_envs().count(), 0);

        let cmd = fixture.settings_for(&fixture.0.join("host"));
        let expected = [
            "MOCIDA_SHADER_DIR",
            "MOCIDA_DLSS",
            "MOCIDA_FOG_VOLUME",
            "MOCIDA_RESIDENT_GLASS",
            "MOCIDA_DEPTH_PREPASS",
            "MOCIDA_PREWARM_LOD",
            "MOCIDA_INDEX_STATIC",
            "MOCIDA_FRAME_PHASES",
        ];
        let settings: Vec<_> = cmd
            .get_envs()
            .map(|(key, _)| key.to_str().unwrap())
            .collect();
        for key in expected {
            assert_eq!(settings.contains(&key), std::env::var_os(key).is_none());
        }
        assert!(settings.iter().all(|key| expected.contains(key)));
    }

    #[test]
    fn renderer_settings_ignore_outside_paths_and_oversized_manifests() {
        let fixture = Fixture::new();
        let host = fixture.0.join("host");
        let entry = fixture.0.join("game.mika");
        for (bad_entry, bad_host) in [
            (entry.to_str().unwrap(), "host"),
            ("game.mika", host.to_str().unwrap()),
            ("game.mika", "../host"),
        ] {
            fixture.manifest(
                bad_entry,
                bad_host,
                serde_json::json!({"MOCIDA_DLSS":"balanced"}),
            );
            assert_eq!(fixture.settings_for(&host).get_envs().count(), 0);
        }

        fixture.manifest(
            "game.mika",
            "host",
            serde_json::json!({"MOCIDA_SHADER_DIR":".."}),
        );
        assert_eq!(fixture.settings_for(&host).get_envs().count(), 0);

        let manifest = fixture.0.join("mocidad.project");
        let mut oversized = fs::read(&manifest).unwrap();
        oversized.resize(MAX_MANIFEST_BYTES as usize + 1, b' ');
        fs::write(manifest, oversized).unwrap();
        assert!(paired_environment(&entry, &host).is_none());
    }
}
