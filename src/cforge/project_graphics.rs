//! Preserve the shader/runtime pairing when the user explicitly selects the
//! project's mui-dev. Never choose or run an executable from a manifest.
use std::{fs, path::Path, process::Command};

pub(super) fn configure(cmd: &mut Command, file: &Path, bin: &Path) {
    let Some(root) = file.parent() else { return };
    let Ok(raw) = fs::read(root.join("mocidad.project")) else {
        return;
    };
    let Ok(project) = serde_json::from_slice::<serde_json::Value>(&raw) else {
        return;
    };
    let Some(entry) = project["play_entry"].as_str() else {
        return;
    };
    let runtime = &project["play_runtime"];
    let Some(host) = runtime[std::env::consts::OS].as_str() else {
        return;
    };
    let (Ok(expected), Ok(actual)) = (root.join(host).canonicalize(), bin.canonicalize()) else {
        return;
    };
    if expected != actual || root.join(entry) != file {
        return;
    }
    let env = &runtime["env"];
    for key in [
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
    ] {
        if let Some(value) = env[key].as_str() {
            if std::env::var_os(key).is_none() && !value.contains('\0') {
                cmd.env(key, value);
            }
        }
    }
    if let Some(dir) = env["MOCIDA_SHADER_DIR"].as_str() {
        let (Ok(base), Ok(path)) = (root.canonicalize(), root.join(dir).canonicalize()) else {
            return;
        };
        if path.starts_with(base)
            && path.is_dir()
            && std::env::var_os("MOCIDA_SHADER_DIR").is_none()
        {
            cmd.env("MOCIDA_SHADER_DIR", path);
        }
    }
}

#[test]
fn renderer_settings_only_follow_the_matching_host() {
    let root = std::env::temp_dir().join(format!("mikasa-gfx-{}", std::process::id()));
    fs::create_dir_all(root.join("shaders")).unwrap();
    let file = root.join("game.mika");
    let bin = root.join("host");
    fs::write(&bin, "").unwrap();
    fs::write(&file, "").unwrap();
    let manifest = serde_json::json!({
        "play_entry":"game.mika",
        "play_runtime":{(std::env::consts::OS):"host","env":{
            "MOCIDA_SHADER_DIR":"shaders","PATH":"invalid","MOCIDA_SCRIPT":"untrusted",
            "MOCIDA_DLSS":"balanced","MOCIDA_FOG_VOLUME":"1","MOCIDA_RESIDENT_GLASS":"1",
            "MOCIDA_DEPTH_PREPASS":"1","MOCIDA_PREWARM_LOD":"1",
            "MOCIDA_INDEX_STATIC":"1","MOCIDA_FRAME_PHASES":"1"
        }}
    });
    fs::write(root.join("mocidad.project"), manifest.to_string()).unwrap();
    let mut cmd = Command::new(&bin);
    configure(&mut cmd, &file, &file);
    assert_eq!(cmd.get_envs().count(), 0);
    configure(&mut cmd, &file, &bin);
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
    let env: Vec<_> = cmd.get_envs().map(|(key, _)| key.to_str().unwrap()).collect();
    for key in expected {
        assert_eq!(env.contains(&key), std::env::var_os(key).is_none());
    }
    assert!(env.iter().all(|key| expected.contains(key)));
    for name in ["game.mika", "host", "mocidad.project"] {
        fs::remove_file(root.join(name)).unwrap();
    }
    fs::remove_dir(root.join("shaders")).unwrap();
    fs::remove_dir(root).unwrap();
}
