//! Extra static link lines for Linux: mocida.a does not re-export SDL.
//! When `MOCIDA_STATIC=1`, pull in vendored SDL3 / image / ttf archives from
//! `MOCIDA_LIB_DIR` so the dual-mode `astra` binary needs no system SDL install.

use std::env;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=MOCIDA_STATIC");
    println!("cargo:rerun-if-env-changed=MOCIDA_LIB_DIR");

    let link_static = env::var("MOCIDA_STATIC").map(|v| v == "1").unwrap_or(false);
    if !link_static || !cfg!(target_os = "linux") {
        return;
    }
    let Ok(lib_dir) = env::var("MOCIDA_LIB_DIR") else {
        return;
    };
    let lib_dir = PathBuf::from(lib_dir);

    let extra_dirs = [
        lib_dir.join("SDL"),
        lib_dir.join("SDL_image"),
        lib_dir.join("SDL_image/external/libwebp"),
        lib_dir.join("SDL_ttf"),
        lib_dir.join("SDL_ttf/external/freetype"),
        lib_dir.join("SDL_ttf/external/harfbuzz"),
        lib_dir.join("SDL_ttf/external/plutosvg"),
        lib_dir.join("SDL_ttf/external/plutovg"),
        lib_dir.join("mimalloc"),
    ];
    for d in &extra_dirs {
        if d.exists() {
            println!("cargo:rustc-link-search=native={}", d.display());
        }
    }

    let static_libs = [
        ("SDL/libSDL3.a", "SDL3"),
        ("SDL_image/libSDL3_image.a", "SDL3_image"),
        ("SDL_image/external/libwebp/libsharpyuv.a", "sharpyuv"),
        ("SDL_image/external/libwebp/libwebp.a", "webp"),
        ("SDL_image/external/libwebp/libwebpdemux.a", "webpdemux"),
        ("SDL_ttf/libSDL3_ttf.a", "SDL3_ttf"),
        ("SDL_ttf/external/freetype/libfreetype.a", "freetype"),
        ("SDL_ttf/external/harfbuzz/libharfbuzz.a", "harfbuzz"),
        ("SDL_ttf/external/plutosvg/libplutosvg.a", "plutosvg"),
        ("SDL_ttf/external/plutovg/libplutovg.a", "plutovg"),
        ("mimalloc/libmimalloc.a", "mimalloc"),
    ];
    for (rel, name) in &static_libs {
        if lib_dir.join(rel).exists() {
            println!("cargo:rustc-link-lib=static={name}");
        }
    }

    // System deps SDL3 / mocida static typically need on Linux.
    for sys in [
        "X11", "Xext", "Xcursor", "Xrandr", "Xfixes", "Xi", "Xss",
        "wayland-client", "wayland-egl", "wayland-cursor", "xkbcommon",
        "EGL", "GL", "gbm", "drm", "asound", "pulse", "pipewire-0.3",
        "dbus-1", "udev", "curl", "ssl", "crypto", "png", "z", "bz2",
        "m", "dl", "pthread",
    ] {
        println!("cargo:rustc-link-lib={sys}");
    }
}
