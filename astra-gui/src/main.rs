//! Astra — dual-mode binary (`astra`).
//!
//! Authored app code is Mikasa: `astra.mika` (UI) + `backend.mika` (logic).
//! This file is the unavoidable mocida host + CLI glue — no app decisions here.

#[path = "backend_gen.rs"]
mod backend;
mod mika_host;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

struct GuiOpts {
    /// Keep the SDL window hidden (`MOCIDA_WINDOW_HIDDEN`). Interactive
    /// users get a normal window; agents pass `--headless` / `--shot`.
    headless: bool,
    /// Capture frame N to this PNG, then quit. Implies headless.
    shot: Option<String>,
    /// Frame index for `MOCIDA_SHOT_FRAME` (past first layout pass).
    shot_frame: u32,
}

impl Default for GuiOpts {
    fn default() -> Self {
        Self {
            headless: false,
            shot: None,
            shot_frame: 8,
        }
    }
}

fn parse_gui_opts(args: &[String]) -> Result<GuiOpts, String> {
    let mut opts = GuiOpts::default();
    if std::env::var_os("ASTRA_GUI_HEADLESS").is_some_and(|v| v == "1")
        || std::env::var_os("MOCIDA_WINDOW_HIDDEN").is_some_and(|v| v == "1")
    {
        opts.headless = true;
    }
    if let Ok(path) = std::env::var("ASTRA_GUI_SHOT") {
        if !path.is_empty() {
            opts.shot = Some(path);
            opts.headless = true;
        }
    }
    if let Ok(n) = std::env::var("ASTRA_GUI_SHOT_FRAME") {
        if let Ok(v) = n.parse::<u32>() {
            opts.shot_frame = v;
        }
    }
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--headless" | "-H" => opts.headless = true,
            "--foreground" | "-F" => opts.headless = false,
            "--shot" => {
                let path = args
                    .get(i + 1)
                    .ok_or_else(|| "usage: --shot <path.png>".to_string())?;
                opts.shot = Some(path.clone());
                opts.headless = true;
                i += 1;
            }
            "--shot-frame" => {
                let n = args
                    .get(i + 1)
                    .ok_or_else(|| "usage: --shot-frame <N>".to_string())?;
                opts.shot_frame = n
                    .parse()
                    .map_err(|_| format!("invalid --shot-frame `{n}`"))?;
                i += 1;
            }
            other if other.starts_with('-') => {
                return Err(format!(
                    "unknown gui flag `{other}` (use: --headless | --foreground | --shot PATH | --shot-frame N)"
                ));
            }
            _ => {}
        }
        i += 1;
    }
    Ok(opts)
}

fn apply_gui_env(opts: &GuiOpts) {
    if opts.headless {
        // Single-threaded startup, before SDL init.
        unsafe {
            std::env::set_var("MOCIDA_WINDOW_HIDDEN", "1");
        }
    }
    if let Some(path) = &opts.shot {
        unsafe {
            std::env::set_var("MOCIDA_SHOT_PATH", path);
            std::env::set_var("MOCIDA_SHOT_FRAME", opts.shot_frame.to_string());
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    match args.first().map(String::as_str) {
        None => run_gui(GuiOpts::default()),
        Some("gui") => match parse_gui_opts(&args[1..]) {
            Ok(opts) => run_gui(opts),
            Err(e) => {
                eprintln!("astra: {e}");
                ExitCode::FAILURE
            }
        },
        Some("update") => match check_for_update() {
            info if info.available => match apply_release(&info.asset_url) {
                Ok(()) => {
                    println!("Astra updated to {}", info.latest);
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("astra: update failed: {e}");
                    ExitCode::FAILURE
                }
            },
            info => {
                println!("Astra is already the latest version ({})", info.latest);
                ExitCode::SUCCESS
            }
        },
        Some("run") => match args.get(1) {
            Some(file) => cli_run(Path::new(file)),
            None => {
                eprintln!("usage: astra run <file.mika>");
                ExitCode::FAILURE
            }
        },
        Some(path) if Path::new(path).exists() => cli_run(Path::new(path)),
        Some(other) => {
            eprintln!(
                "astra: unknown command `{other}` (use: run <file> | update | gui [--headless] [--shot PATH])"
            );
            ExitCode::FAILURE
        }
    }
}

fn cli_run(file: &Path) -> ExitCode {
    use astra_vm::interp::Interpreter;
    use mikasa_syntax::program::parse_program;

    let src = match std::fs::read_to_string(file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("astra: could not read {}: {e}", file.display());
            return ExitCode::FAILURE;
        }
    };
    let prog = parse_program(&src);
    if !prog.errors.is_empty() {
        for err in &prog.errors {
            eprintln!(
                "astra: syntax error @ {}..{}: {}",
                err.span.start, err.span.end, err.message
            );
        }
        return ExitCode::FAILURE;
    }
    match Interpreter::new().run_program(&prog) {
        Ok(_) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!(
                "astra: runtime error @ {}..{}: {}",
                e.span.start, e.span.end, e.message
            );
            ExitCode::FAILURE
        }
    }
}

const MUI_BAKED: &str = include_str!("../astra.mika");

fn mui_path() -> std::path::PathBuf {
    // External apps (e.g. MoonLight) point the host at their `.mika` UI:
    //   ASTRA_MUI_PATH=/path/to/moonlight.mika astra gui
    if let Ok(p) = std::env::var("ASTRA_MUI_PATH") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("astra.mika")
}

/// Register assets under absolute paths so `mocida://` resolves no matter
/// which directory the binary was launched from.
///
/// Scans `assets/icons/*.png` so hosted apps (MoonLight etc.) can ship their
/// own SF-Symbols-like fallbacks next to the `.mika` UI.
fn register_assets(manifest_dir: &Path) {
    let mac_icon = manifest_dir.join("assets").join("astra-icon-mac.png");
    if mac_icon.is_file() {
        mocida::bundle::set("mocida://icon", &mac_icon.to_string_lossy());
    }
    let win_icon = manifest_dir.join("assets").join("astra-icon-win.png");
    if win_icon.is_file() {
        mocida::bundle::set("mocida://astra-icon-win.png", &win_icon.to_string_lossy());
    }
    let logo = manifest_dir.join("assets").join("astra-logo.png");
    if logo.is_file() {
        mocida::bundle::set("mocida://astra-logo.png", &logo.to_string_lossy());
    }
    let icons_dir = manifest_dir.join("assets").join("icons");
    if let Ok(entries) = std::fs::read_dir(&icons_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("png") {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            mocida::bundle::set(
                &format!("mocida://icons/{name}"),
                &path.to_string_lossy(),
            );
        }
    }
}

struct ReleaseInfo {
    latest: String,
    available: bool,
    asset_url: String,
}

fn check_for_update() -> ReleaseInfo {
    let current = backend::current_version();
    let body = std::process::Command::new("curl")
        .args([
            "-sSL",
            "-H",
            "User-Agent: astra",
            "https://api.github.com/repos/liy77/mikasa/releases/latest",
        ])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    let os_key = if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "apple"
    } else {
        "linux"
    };
    let described = backend::describe_update(&body, &current, os_key);
    let parts: Vec<&str> = described.splitn(4, '|').collect();
    ReleaseInfo {
        latest: parts.get(1).unwrap_or(&"").to_string(),
        available: parts.get(2).copied() == Some("yes"),
        asset_url: parts.get(3).unwrap_or(&"").to_string(),
    }
}

fn apply_release(url: &str) -> Result<(), String> {
    if url.is_empty() {
        return Err("no release asset for this platform".into());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let tmp = exe.with_extension("new");
    let status = std::process::Command::new("curl")
        .args(["-sSL", "-o"])
        .arg(&tmp)
        .arg(url)
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err("download failed".into());
    }
    std::fs::rename(&tmp, &exe).map_err(|e| e.to_string())
}

mod backend_run {
    use std::cell::RefCell;
    use std::rc::Rc;

    use astra_vm::interp::Interpreter;
    use mikasa_syntax::program::parse_program;

    pub struct RunResult {
        pub output: String,
        pub error: Option<String>,
    }

    pub fn run(src: &str) -> RunResult {
        let prog = parse_program(src);
        if !prog.errors.is_empty() {
            let msg = prog
                .errors
                .iter()
                .map(|e| format!("syntax @ {}..{}: {}", e.span.start, e.span.end, e.message))
                .collect::<Vec<_>>()
                .join("\n");
            return RunResult {
                output: String::new(),
                error: Some(msg),
            };
        }
        let buf: Rc<RefCell<String>> = Rc::new(RefCell::new(String::new()));
        let result = Interpreter::with_output(Rc::clone(&buf)).run_program(&prog);
        let output = buf.borrow().clone();
        RunResult {
            output,
            error: result
                .err()
                .map(|e| format!("runtime @ {}..{}: {}", e.span.start, e.span.end, e.message)),
        }
    }
}

fn read_mui_source() -> String {
    std::fs::read_to_string(mui_path()).unwrap_or_else(|_| MUI_BAKED.to_string())
}

fn run_gui(opts: GuiOpts) -> ExitCode {
    apply_gui_env(&opts);
    match try_run_gui(opts) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("astra: failed to open the GUI: {e}");
            ExitCode::FAILURE
        }
    }
}

fn try_run_gui(opts: GuiOpts) -> Result<(), Box<dyn std::error::Error>> {
    // External Mikasa apps (MoonLight, …): UI + backend.mika via Astra — no
    // app-specific Rust. Built-in Astra playground keeps the transpiled backend.
    if std::env::var_os("ASTRA_MUI_PATH").is_some() {
        return try_run_mika_app(opts);
    }
    try_run_astra_playground(opts)
}

fn try_run_mika_app(opts: GuiOpts) -> Result<(), Box<dyn std::error::Error>> {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;

    use mocida::{App, Color};
    use mui_runtime::Reactive;

    let ui_path = mui_path();
    let backend_path = mika_host::sibling_backend(&ui_path);
    let mut backend = mika_host::MikaBackend::load(&backend_path)
        .map_err(|e| format!("backend {}: {e}", backend_path.display()))?;

    let mui_src = read_mui_source();
    let doc = mui_syntax::parse(&mui_src);
    let view = mui_runtime::entry_view(&doc).ok_or("no view found in UI .mika")?;
    let view_name = view.name.clone();
    let cfg = mui_runtime::window_config(&doc, &view_name);

    mui_runtime::prefer_custom_titlebar(&cfg);
    mui_runtime::prefer_renderer(&cfg);

    // Host builtins first, then the app's own `assets/icons/*.png` so MoonLight
    // (and other ASTRA_MUI_PATH apps) can override / extend the icon map.
    register_assets(Path::new(env!("CARGO_MANIFEST_DIR")));
    if let Some(parent) = ui_path.parent() {
        let bundle = parent.join("app.bundle");
        if bundle.is_file() {
            mocida::bundle::load_manifest(&bundle.to_string_lossy());
        }
        register_assets(parent);
    }

    let (br, bg, bb, _) = cfg.background;
    let mut app = App::new(&cfg.title, cfg.width, cfg.height)?;
    app.set_background_color(Color::rgb(br as i32, bg as i32, bb as i32));
    if let Some(name) = &cfg.name {
        mocida::bundle::set_name(name);
        let _ = app.set_name(name);
    }
    if let Some(id) = &cfg.id {
        let _ = app.set_app_id(id);
    }
    if cfg.min_width > 0 || cfg.min_height > 0 {
        app.set_min_size(cfg.min_width, cfg.min_height);
    }
    mui_runtime::apply_render_config(&mut app, &cfg);
    mui_runtime::apply_backdrop(&cfg);
    mocida::text::search_fonts();
    // Cross-platform UI + mono stacks (Linux Xvfb, macOS, Windows).
    for fam in [
        "Inter",
        "Segoe UI",
        "Noto Sans",
        "SF Pro Text",
        "SF Pro Display",
        "Helvetica Neue",
        "Arial",
        "Cascadia Mono",
        "Cascadia Code",
        "JetBrains Mono",
        "Consolas",
        "SF Mono",
        "DejaVu Sans Mono",
        "Liberation Mono",
        "Noto Sans Mono",
    ] {
        let _ = mocida::text::get_font(fam);
    }

    let mut initial = backend.gui_seed();
    let watch = backend.gui_watch();
    let loaded = mui_syntax::loader::load_from(&mui_src, &ui_path);
    let components = loaded.registry();
    let (children, reactive) =
        mui_runtime::build_view_seeded(view, &components, &initial)?;
    for (k, v) in &initial {
        if let Ok(n) = v.parse::<i32>() {
            if reactive.get(k).is_some() {
                reactive.set_int(k, n);
                continue;
            }
        }
        reactive.set_str(k, v);
    }

    let slot: Rc<RefCell<Option<Reactive>>> = Rc::new(RefCell::new(Some(reactive)));
    app.set_children(children);

    let app_ptr = app.as_ptr();
    let source_cell = Rc::new(RefCell::new(mui_src));
    let last_mtime: Rc<RefCell<Option<std::time::SystemTime>>> = Rc::new(RefCell::new(None));
    let last_size = Rc::new(std::cell::Cell::new((0i32, 0i32, 0i32, 0i32)));
    let shot_quit_after = opts.shot.as_ref().map(|_| opts.shot_frame.saturating_add(2));
    let tick_n = Rc::new(std::cell::Cell::new(0u32));
    let last_watch: Rc<RefCell<HashMap<String, i32>>> = Rc::new(RefCell::new(HashMap::new()));
    let backend_cell = Rc::new(RefCell::new(backend));
    let watch_names = Rc::new(watch);
    let ui_path_cell = Rc::new(ui_path.clone());

    let rebuild = {
        let tick_slot = Rc::clone(&slot);
        let source_cell = Rc::clone(&source_cell);
        let ui_path_cell = Rc::clone(&ui_path_cell);
        move || {
            let mut seed = tick_slot
                .borrow()
                .as_ref()
                .map(|r| r.values())
                .unwrap_or_default();
            let src = source_cell.borrow().clone();
            let loaded = mui_syntax::loader::load_from(&src, ui_path_cell.as_path());
            let comps = loaded.registry();
            if let Some(v) = mui_runtime::entry_view(&loaded.entry) {
                if let Ok((c, r)) = mui_runtime::build_view_seeded(v, &comps, &seed) {
                    let raw = c.into_raw();
                    unsafe {
                        mocida::sys::UIApp_SetChildren(app_ptr, raw);
                    }
                    *tick_slot.borrow_mut() = Some(r);
                }
            }
        }
    };

    let tick_slot = Rc::clone(&slot);
    let watch_source = Rc::clone(&source_cell);
    app.on_tick(move || {
        let n = tick_n.get().saturating_add(1);
        tick_n.set(n);
        if let Some(after) = shot_quit_after {
            if n >= after {
                std::process::exit(0);
            }
        }

        let cur_m = std::fs::metadata(ui_path_cell.as_path())
            .ok()
            .and_then(|md| md.modified().ok());
        if let Some(m) = cur_m {
            let prev = *last_mtime.borrow();
            if prev != Some(m) {
                *last_mtime.borrow_mut() = Some(m);
                if prev.is_some() {
                    *watch_source.borrow_mut() = read_mui_source();
                    rebuild();
                }
            }
        }

        let cur_size = unsafe {
            (
                mocida::sys::UIApp_GetWidthG(),
                mocida::sys::UIApp_GetHeightG(),
                mocida::sys::UIScreen_GetWidth(),
                mocida::sys::UIScreen_GetHeight(),
            )
        };
        if cur_size.0 > 0 && cur_size.1 > 0 && cur_size != last_size.get() {
            last_size.set(cur_size);
            rebuild();
        }

        if let Some(r) = tick_slot.borrow().as_ref() {
            let state = mika_host::state_json(r);
            let mut be = backend_cell.borrow_mut();

            // Watched counter / command signals (fire on value change).
            for name in watch_names.iter() {
                let cur = r.get(name).unwrap_or(0);
                let prev = last_watch.borrow().get(name).copied();
                last_watch.borrow_mut().insert(name.clone(), cur);
                if let Some(p) = prev {
                    if p != cur {
                        match be.gui_on(name, &state) {
                            Ok(patch) if !patch.is_empty() => {
                                if let Some(action) = mika_host::apply_patch(r, &patch) {
                                    mika_host::run_host_action(r, action);
                                }
                            }
                            Err(e) => {
                                r.set_str("term_log", &format!("gui_on({name}): {e}\n"));
                            }
                            _ => {}
                        }
                    }
                }
            }

            // Async drain (ACP pipes, …).
            let state2 = mika_host::state_json(r);
            match be.gui_poll(&state2) {
                Ok(patch) if !patch.is_empty() && patch != "{}" => {
                    if let Some(action) = mika_host::apply_patch(r, &patch) {
                        mika_host::run_host_action(r, action);
                    }
                }
                Err(e) => {
                    let prev = r.get_str("term_log").unwrap_or_default();
                    r.set_str("term_log", &format!("{prev}gui_poll: {e}\n"));
                }
                _ => {}
            }
        }

        let dirty = tick_slot
            .borrow()
            .as_ref()
            .map(|r| r.take_dirty())
            .unwrap_or(false);
        if dirty {
            rebuild();
        }
    });

    app.show().run();
    drop(slot);
    Ok(())
}

fn try_run_astra_playground(opts: GuiOpts) -> Result<(), Box<dyn std::error::Error>> {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    register_assets(manifest_dir);

    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;

    use mocida::{App, Color};
    use mui_runtime::Reactive;

    let mui_src = read_mui_source();
    let doc = mui_syntax::parse(&mui_src);
    let view = mui_runtime::entry_view(&doc).ok_or("no view found in astra.mika")?;
    let view_name = view.name.clone();
    let cfg = mui_runtime::window_config(&doc, &view_name);

    mui_runtime::prefer_custom_titlebar(&cfg);
    mui_runtime::prefer_renderer(&cfg);

    let bundle = manifest_dir.join("app.bundle");
    if bundle.is_file() {
        mocida::bundle::load_manifest(&bundle.to_string_lossy());
    }
    register_assets(manifest_dir);

    let (br, bg, bb, _) = cfg.background;
    let mut app = App::new(&cfg.title, cfg.width, cfg.height)?;
    register_assets(manifest_dir);
    app.set_background_color(Color::rgb(br as i32, bg as i32, bb as i32));
    if let Some(name) = &cfg.name {
        mocida::bundle::set_name(name);
        let _ = app.set_name(name);
    }
    if let Some(id) = &cfg.id {
        let _ = app.set_app_id(id);
    }
    if cfg.min_width > 0 || cfg.min_height > 0 {
        app.set_min_size(cfg.min_width, cfg.min_height);
    }

    mui_runtime::apply_render_config(&mut app, &cfg);
    mui_runtime::apply_backdrop(&cfg);
    let app_icon = if cfg!(target_os = "macos") {
        "mocida://icon"
    } else {
        "mocida://astra-icon-win.png"
    };
    if !app.set_window_icon(app_icon).unwrap_or(false) {
        mui_runtime::set_default_window_icon(&mut app);
    }

    mocida::text::search_fonts();
    for fam in [
        "Inter",
        "Segoe UI",
        "Noto Sans",
        "SF Pro Text",
        "SF Pro Display",
        "Helvetica Neue",
        "Arial",
        "Cascadia Mono",
        "Cascadia Code",
        "JetBrains Mono",
        "Consolas",
        "SF Mono",
        "DejaVu Sans Mono",
        "Liberation Mono",
        "Noto Sans Mono",
    ] {
        let _ = mocida::text::get_font(fam);
    }

    let source_cell = Rc::new(RefCell::new(mui_src.clone()));
    let loaded = mui_syntax::loader::load_from(&mui_src, Path::new("astra.mika"));
    let components = loaded.registry();
    let mut initial = HashMap::new();
    initial.insert("version".into(), backend::current_version());
    initial.insert("output".into(), backend::ready_message());
    initial.insert("source".into(), backend::default_source());
    let (children, reactive) =
        mui_runtime::build_view_seeded(view, &components, &initial)?;
    reactive.set_str("version", &backend::current_version());
    reactive.set_str("output", &backend::ready_message());
    reactive.set_str("source", &backend::default_source());

    let slot: Rc<RefCell<Option<Reactive>>> = Rc::new(RefCell::new(Some(reactive)));
    app.set_children(children);

    let assets_registered = Rc::new(std::cell::Cell::new(false));
    let app_ptr = app.as_ptr();
    let tick_slot = Rc::clone(&slot);
    let last_run = Rc::new(RefCell::new(0i32));
    let last_update = Rc::new(RefCell::new(0i32));
    let last_open = Rc::new(RefCell::new(0i32));
    let last_size = std::rc::Rc::new(std::cell::Cell::new((0i32, 0i32, 0i32, 0i32)));
    let watch_source = Rc::clone(&source_cell);
    let last_mtime: Rc<RefCell<Option<std::time::SystemTime>>> = Rc::new(RefCell::new(None));
    let shot_quit_after = opts.shot.as_ref().map(|_| opts.shot_frame.saturating_add(2));
    let tick_n = Rc::new(std::cell::Cell::new(0u32));

    let rebuild = {
        let tick_slot = Rc::clone(&tick_slot);
        let source_cell = Rc::clone(&source_cell);
        move || {
            let mut seed = tick_slot
                .borrow()
                .as_ref()
                .map(|r| r.values())
                .unwrap_or_default();
            // Keep host-owned strings across rebuilds.
            seed.insert("version".into(), backend::current_version());
            let src = source_cell.borrow().clone();
            let loaded = mui_syntax::loader::load_from(&src, Path::new("astra.mika"));
            let comps = loaded.registry();
            if let Some(v) = mui_runtime::entry_view(&loaded.entry) {
                if let Ok((c, r)) = mui_runtime::build_view_seeded(v, &comps, &seed) {
                    let raw = c.into_raw();
                    unsafe {
                        mocida::sys::UIApp_SetChildren(app_ptr, raw);
                    }
                    *tick_slot.borrow_mut() = Some(r);
                }
            }
        }
    };

    let assets_flag = Rc::clone(&assets_registered);
    app.on_tick(move || {
        if !assets_flag.get() {
            assets_flag.set(true);
            register_assets(Path::new(env!("CARGO_MANIFEST_DIR")));
            rebuild();
        }

        let n = tick_n.get().saturating_add(1);
        tick_n.set(n);
        if let Some(after) = shot_quit_after {
            if n >= after {
                // Avoid UIApp_CloseG + App::Drop double-free in mocida teardown.
                std::process::exit(0);
            }
        }

        let cur_m = std::fs::metadata(mui_path())
            .ok()
            .and_then(|md| md.modified().ok());
        if let Some(m) = cur_m {
            let prev = *last_mtime.borrow();
            if prev != Some(m) {
                *last_mtime.borrow_mut() = Some(m);
                if prev.is_some() {
                    *watch_source.borrow_mut() = read_mui_source();
                    rebuild();
                }
            }
        }

        let cur_size = unsafe {
            (
                mocida::sys::UIApp_GetWidthG(),
                mocida::sys::UIApp_GetHeightG(),
                mocida::sys::UIScreen_GetWidth(),
                mocida::sys::UIScreen_GetHeight(),
            )
        };
        if cur_size.0 > 0 && cur_size.1 > 0 && cur_size != last_size.get() {
            last_size.set(cur_size);
            rebuild();
        }

        if let Some(r) = tick_slot.borrow().as_ref() {
            if mocida::input::key_down("F1") {
                r.set_int("nav", 0);
            } else if mocida::input::key_down("F2") {
                r.set_int("nav", 1);
            } else if mocida::input::key_down("F3") {
                r.set_int("nav", 2);
            }

            let run_n = r.get("run_trigger").unwrap_or(0);
            if run_n != *last_run.borrow() {
                *last_run.borrow_mut() = run_n;
                let path = r.get_str("path_field").unwrap_or_default();
                let src = if !path.is_empty() && Path::new(&path).is_file() {
                    std::fs::read_to_string(&path).unwrap_or_default()
                } else {
                    r.get_str("source").unwrap_or_default()
                };
                let res = backend_run::run(&src);
                let failed = res.error.is_some();
                let err = res.error.unwrap_or_default();
                r.set_str(
                    "output",
                    &backend::format_run_output(&res.output, &err),
                );
                r.set_str("status", &backend::format_run_status(failed));
            }

            let open_n = r.get("open_trigger").unwrap_or(0);
            if open_n != *last_open.borrow() {
                *last_open.borrow_mut() = open_n;
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Mikasa", &["mika", "crs"])
                    .pick_file()
                {
                    let p = path.to_string_lossy().into_owned();
                    match std::fs::read_to_string(&p) {
                        Ok(src) => {
                            r.set_str("source", &src);
                            r.set_str("path_field", &p);
                            r.set_str("output", "");
                        }
                        Err(e) => r.set_str("output", &e.to_string()),
                    }
                }
            }

            let upd_n = r.get("update_trigger").unwrap_or(0);
            if upd_n != *last_update.borrow() {
                *last_update.borrow_mut() = upd_n;
                let info = check_for_update();
                let msg = if info.available {
                    match apply_release(&info.asset_url) {
                        Ok(()) => backend::update_applied(&info.latest),
                        Err(e) => backend::update_failed(&e),
                    }
                } else {
                    backend::update_current(&info.latest)
                };
                r.set_str("update_status", &msg);
            }
        }

        let dirty = tick_slot
            .borrow()
            .as_ref()
            .map(|r| r.take_dirty())
            .unwrap_or(false);
        if dirty {
            rebuild();
        }
    });

    app.show().run();
    drop(slot);
    Ok(())
}
