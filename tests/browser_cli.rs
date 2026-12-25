//! Exercises an installed Chromium/Edge against an isolated local server.
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};
struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
struct Server {
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
    url: String,
}
impl Server {
    fn new() -> Self {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        socket.set_nonblocking(true).unwrap();
        let url = format!("http://{}/", socket.local_addr().unwrap());
        let stop = Arc::new(AtomicBool::new(false));
        let done = stop.clone();
        let worker = thread::spawn(move || {
            while !done.load(Ordering::Relaxed) {
                match socket.accept() {
                    Ok((mut s, _)) => {
                        // Chrome can preconnect before sending an HTTP request; an idle socket must not block the actual navigation.
                        thread::spawn(move || {
                            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
                            let mut req = Vec::new();
                            let mut chunk = [0u8; 4096];
                            while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                                let n = s.read(&mut chunk).unwrap_or(0);
                                if n == 0 || req.len() + n > 16384 {
                                    return;
                                }
                                req.extend_from_slice(&chunk[..n]);
                            }
                            let body = r#"<!doctype html><title>Mikasa browser QA</title><button id="btn" onclick="document.querySelector('#status').textContent='clicked'">Click</button><span id="status">start</span><input id="input" value="before" oninput="document.querySelector('#out').textContent=this.value;this.dataset.trusted=String(event.isTrusted)"><span id="out"></span><textarea id="area">before</textarea><div id="editable" contenteditable="true">before</div><input id="readonly" readonly value="unchanged"><script>setTimeout(()=>{let x=document.createElement('div');x.id='later';x.textContent='ready';document.body.append(x)},350)</script>"#;
                            let _=write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body);
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5))
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            stop,
            worker: Some(worker),
            url,
        }
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}
fn executable() -> Option<String> {
    if let Ok(p) = std::env::var("MIKASA_TEST_BROWSER") {
        return Some(p);
    }
    for command in [
        // Prefer the stable installed browser packages on Linux runners.
        // Chromium distribution launchers may require a separate snap service.
        "google-chrome-stable",
        "google-chrome",
        "microsoft-edge-stable",
        "microsoft-edge",
        "msedge",
        "chromium",
        "chromium-browser",
    ] {
        if let Some(path) = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .filter(|p| p.is_absolute())
            .map(|p| {
                p.join(if cfg!(windows) {
                    format!("{command}.exe")
                } else {
                    command.into()
                })
            })
            .find(|p| p.is_file())
        {
            return Some(path.to_string_lossy().into_owned());
        }
    }
    if cfg!(windows)
        && Path::new("C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe").is_file()
    {
        return Some("edge".into());
    }
    if cfg!(target_os = "macos")
        && Path::new("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome").is_file()
    {
        return Some("chrome".into());
    }
    None
}
fn literal(s: &str) -> String {
    serde_json::to_string(s).unwrap()
}
fn run(dir: &Path, args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .current_dir(dir)
        .env_remove("CFORGE_TARGET")
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_TARGET_DIR", dir.join("rust-target"))
        .env("CARGO_NET_OFFLINE", "true")
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "args={args:?}\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .replace("\r\n", "\n")
}
const SOURCE: &str = r##"
import { Browser, Page, Locator, BrowserValue } from @browser
func main() {
    browser = Browser::launchWithOptions(__EXEC__,true,30000)
    println(browser.valid())
    if !browser.valid() {
        println(browser.error())
        return
    }
    page = browser.newPage(5000)
    println(page.valid())
    nav = page.navigate(__URL__,15000)
    if nav != 0 { println(page.error()) }
    println(nav==0)
    title = page.title(10000)
    if !title.valid() { println(title.error()) }
    println(title.valid() && title.text()=="Mikasa browser QA")
    title.close()
    wait = page.waitForSelector("#later",10000)
    if wait != 0 { println(page.error()) }
    println(wait==0)
    button = page.locator("#btn")
    println(button.valid() && button.click(5000)==0)
    status = page.text("#status",5000)
    println(status.valid() && status.text()=="clicked")
    status.close()
    input = page.locator("#input")
    println(input.fill("Mikasa",5000)==0)
    filled = page.text("#out",5000)
    if !filled.valid() || filled.text()!="Mikasa" { println(filled.text()); println(filled.error()) }
    println(filled.valid() && filled.text()=="Mikasa")
    filled.close()
    println(input.typeText("!",5000)==0)
    result = page.text("#out",5000)
    if !result.valid() || result.text()!="Mikasa!" { println(result.text()); println(result.error()) }
    println(result.valid() && result.text()=="Mikasa!")
    result.close()
    trusted = input.attribute("data-trusted",5000)
    println(trusted.valid() && trusted.text()=="true")
    trusted.close()
    caret = page.evaluate("(document.querySelector('#input').setSelectionRange(2,4), true)",5000)
    println(caret.valid() && caret.json()=="true")
    caret.close()
    println(input.typeText("XX",5000)==0)
    inserted = page.text("#out",5000)
    println(inserted.valid() && inserted.text()=="MiXXsa!")
    inserted.close()
    println(input.fill("",5000)==0)
    empty = page.text("#out",5000)
    println(empty.valid() && empty.text()=="")
    empty.close()
    area = page.locator("#area")
    println(area.fill("text",5000)==0 && area.typeText("!",5000)==0)
    areaValue = page.evaluate("document.querySelector('#area').value",5000)
    println(areaValue.valid() && areaValue.text()=="text!")
    areaValue.close()
    area.close()
    edit = page.locator("#editable")
    println(edit.fill("hello",5000)==0 && edit.typeText("!",5000)==0)
    editValue = page.text("#editable",5000)
    println(editValue.valid() && editValue.text()=="hello!")
    editValue.close()
    edit.close()
    readonly = page.locator("#readonly")
    println(readonly.fill("wrong",5000)<0)
    readonly.close()
    attr = input.attribute("id",5000)
    println(attr.valid() && attr.text()=="input")
    attr.close()
    value = page.evaluate("({sum:40+2})",5000)
    println(value.valid() && value.json()=="{\"sum\":42}")
    value.close()
    println(page.waitForSelector("#nonexistent",100)==-8)
    println(page.screenshot(__PNG__,5000)==0)
    println(page.screenshot(__PNG__,5000)<0)
    println(button.close()==0 && input.close()==0)
    println(page.close(5000)==0)
    println(browser.close(5000)==0 && !browser.valid())
}
"##;
#[test]
fn browser_cdp_real_across_backends() {
    let Some(executable) = executable() else {
        eprintln!("skipping browser integration: installed Chromium/Edge not found; set MIKASA_TEST_BROWSER");
        return;
    };
    eprintln!("browser integration executable: {executable}");
    let root =
        Scratch(std::env::temp_dir().join(format!("mikasa-browser-qa-{}", std::process::id())));
    fs::create_dir(&root.0).unwrap();
    let server = Server::new();
    let mut backends = vec![
        ("vm", vec!["run", "--backend", "vm"]),
        ("owned", vec!["run", "--backend", "vm", "--owned"]),
    ];
    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    backends.push(("native", vec!["run", "--services"]));
    #[cfg(feature = "jit")]
    backends.push(("jit", vec!["run", "--backend", "jit"]));
    backends.push(("rust", vec!["run", "--backend", "rust"]));
    for (name, args) in backends {
        let dir = root.0.join(name);
        fs::create_dir(&dir).unwrap();
        let png = dir.join("screen.png");
        let source = SOURCE
            .replace("__EXEC__", &literal(&executable.replace('\\', "/")))
            .replace("__URL__", &literal(&server.url))
            .replace(
                "__PNG__",
                &literal(&png.to_string_lossy().replace('\\', "/")),
            );
        fs::write(dir.join("main.mika"), source).unwrap();
        fs::write(
            dir.join("properties.kson"),
            "name='browser_qa'\nversion='0.1.0'\nedition=2021\n",
        )
        .unwrap();
        run(&dir, &["check", "main.mika"]);
        let output = run(&dir, &args);
        // The generated-Rust launcher includes a build banner before the user's output.
        // Assert the exact program output and do not discard failure lines.
        let actual = if name == "rust" {
            output
                .split_once("> browser_qa v0.1.0:\n\n")
                .map_or(output.as_str(), |(_, program)| program)
        } else {
            output.as_str()
        };
        assert_eq!(actual, "true\n".repeat(30), "backend {name}");
        let image = fs::read(png).unwrap();
        assert!(
            image.starts_with(b"\x89PNG\r\n\x1a\n") && image.len() > 1000,
            "backend {name}"
        );
    }
}

#[cfg(unix)]
#[test]
fn browser_startup_reports_bounded_stderr_and_the_failed_stage() {
    use std::os::unix::fs::PermissionsExt;
    let root = Scratch(
        std::env::temp_dir().join(format!("mikasa-browser-startup-qa-{}", std::process::id())),
    );
    fs::create_dir(&root.0).unwrap();
    for (name, body, status, timeout, marker) in [
        ("exit", "#!/bin/sh\nyes 'diagnostic noise' | head -c 100000 >&2\necho 'intentional startup failure' >&2\nexit 42\n", -5, 3000, "intentional startup failure"),
        ("timeout", "#!/bin/sh\necho 'intentional startup wait' >&2\nexec sleep 30\n", -8, 300, "intentional startup wait"),
    ] {
        let dir=root.0.join(name);
        fs::create_dir(&dir).unwrap();
        let executable=dir.join("failing-browser");
        fs::write(&executable,body).unwrap();
        fs::set_permissions(&executable,fs::Permissions::from_mode(0o700)).unwrap();
        let source=r#"
import { Browser } from @browser
func main() {
    browser = Browser::launchWithOptions(__EXEC__,true,__TIMEOUT__)
    println(browser.valid())
    println(browser.status())
    println(browser.error())
    browser.close(1000)
}
"#.replace("__EXEC__",&literal(&executable.to_string_lossy())).replace("__TIMEOUT__",&timeout.to_string());
        fs::write(dir.join("main.mika"),source).unwrap();
        fs::write(dir.join("properties.kson"),"name='browser_startup_qa'\nversion='0.1.0'\nedition=2021\n").unwrap();
        let output=run(&dir,&["run","--backend","vm"]);
        assert!(output.starts_with(&format!("false\n{status}\n")), "{name}: {output}");
        assert!(output.contains("Browser startup (DevTools endpoint)") && output.contains(marker), "{name}: {output}");
        assert!(output.len()<=8250,"{name}: unbounded diagnostic: {} bytes",output.len());
    }
}
