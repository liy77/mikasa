#![allow(dead_code, unused_imports, unused_mut, unused_variables, clippy::all)]
#[allow(dead_code)]
pub trait __CopperVecExt<T: Clone> {
    fn map<U, F: FnMut(T) -> U>(&self, f: F) -> Vec<U>;
    fn filter<F: FnMut(T) -> bool>(&self, f: F) -> Vec<T>;
    fn find<F: FnMut(T) -> bool>(&self, f: F) -> Option<T>;
    fn any<F: FnMut(T) -> bool>(&self, f: F) -> bool;
    fn all<F: FnMut(T) -> bool>(&self, f: F) -> bool;
    fn for_each<F: FnMut(T)>(&self, f: F);
    fn reduce<U, F: FnMut(U, T) -> U>(&self, init: U, f: F) -> U;
    fn reversed(&self) -> Vec<T>;
    fn sorted(&self) -> Vec<T>
    where
        T: PartialOrd;
    /// Display-friendly list text for `$vec` / `${vec.show()}` interpolation.
    fn show(&self) -> String
    where
        T: std::fmt::Display;
}
impl<T: Clone> __CopperVecExt<T> for [T] {
    fn map<U, F: FnMut(T) -> U>(&self, mut f: F) -> Vec<U> {
        self.iter().cloned().map(|x| f(x)).collect()
    }
    fn filter<F: FnMut(T) -> bool>(&self, mut f: F) -> Vec<T> {
        self.iter().cloned().filter(|x| f(x.clone())).collect()
    }
    fn find<F: FnMut(T) -> bool>(&self, mut f: F) -> Option<T> {
        self.iter().cloned().find(|x| f(x.clone()))
    }
    fn any<F: FnMut(T) -> bool>(&self, mut f: F) -> bool {
        self.iter().cloned().any(|x| f(x))
    }
    fn all<F: FnMut(T) -> bool>(&self, mut f: F) -> bool {
        self.iter().cloned().all(|x| f(x))
    }
    fn for_each<F: FnMut(T)>(&self, mut f: F) {
        for x in self.iter().cloned() {
            f(x);
        }
    }
    fn reduce<U, F: FnMut(U, T) -> U>(&self, mut init: U, mut f: F) -> U {
        for x in self.iter().cloned() {
            init = f(init, x);
        }
        init
    }
    fn reversed(&self) -> Vec<T> {
        let mut v = self.to_vec();
        v.reverse();
        v
    }
    fn sorted(&self) -> Vec<T>
    where
        T: PartialOrd,
    {
        let mut v = self.to_vec();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        v
    }
    fn show(&self) -> String
    where
        T: std::fmt::Display,
    {
        let mut s = String::from("[");
        for (i, x) in self.iter().enumerate() {
            if i > 0 {
                s.push_str(", ");
            }
            s.push_str(&x.to_string());
        }
        s.push(']');
        s
    }
}

pub fn input(prompt: &str) -> String {
    print!("{}", prompt);
    std::io::Write::flush(&mut std::io::stdout()).ok();
    let mut buf = String::new();
    std::io::stdin()
        .read_line(&mut buf)
        .expect("failed to read stdin");
    return buf.trim_end().to_string();
}
pub fn readln() -> String {
    let mut buf = String::new();
    std::io::stdin()
        .read_line(&mut buf)
        .expect("failed to read stdin");
    return buf.trim_end().to_string();
}
pub fn exit(code: i32) -> () {
    std::process::exit(code);
}
pub fn die(msg: &str) -> () {
    eprintln!("{}", msg);
    std::process::exit(1);
}
pub fn sleep_ms(ms: u64) -> () {
    std::thread::sleep(std::time::Duration::from_millis(ms));
}
pub fn env(name: &str) -> String {
    return std::env::var(name).unwrap_or_default();
}
pub fn exists(path: &str) -> bool {
    return std::path::Path::new(path).exists();
}
pub fn is_file(path: &str) -> bool {
    return std::path::Path::new(path).is_file();
}
pub fn is_dir(path: &str) -> bool {
    return std::path::Path::new(path).is_dir();
}
pub fn read_file(path: &str) -> String {
    return std::fs::read_to_string(path).expect("read_file failed");
}
pub fn write_file(path: &str, content: &str) -> () {
    std::fs::write(path, content).expect("write_file failed");
}
pub fn trim(s: &str) -> String {
    return s.trim().to_string();
}
pub fn panic_if(cond: bool, msg: &str) -> () {
    if cond {
        panic!("{}", msg);
    }
}
pub fn read_int(prompt: &str) -> i64 {
    loop {
        print!("{}", prompt);
        std::io::Write::flush(&mut std::io::stdout()).ok();
        let mut buf = String::new();
        std::io::stdin()
            .read_line(&mut buf)
            .expect("failed to read stdin");
        return match buf.trim().parse::<i64>() {
            Ok(n) => n,
            Err(_) => {
                eprintln!("invalid integer, try again");
                continue;
            }
        };
    }
}
pub fn read_float(prompt: &str) -> f64 {
    loop {
        print!("{}", prompt);
        std::io::Write::flush(&mut std::io::stdout()).ok();
        let mut buf = String::new();
        std::io::stdin()
            .read_line(&mut buf)
            .expect("failed to read stdin");
        return match buf.trim().parse::<f64>() {
            Ok(n) => n,
            Err(_) => {
                eprintln!("invalid number, try again");
                continue;
            }
        };
    }
}
pub fn now_ms() -> i64 {
    return std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
}
pub fn args() -> Vec<String> {
    return std::env::args().skip(1).collect();
}
pub fn append_file(path: &str, content: &str) -> () {
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut f| std::io::Write::write_all(&mut f, content.as_bytes()))
        .unwrap_or_else(|e| panic!("append_file({}): {}", path, e));
}
pub fn list_dir(path: &str) -> Vec<String> {
    return match std::fs::read_dir(path) {
        Ok(it) => it
            .filter_map(|e| e.ok())
            .map(|e| e.path().display().to_string())
            .collect(),
        Err(_) => Vec::new(),
    };
}
pub fn run(cmd: &str) -> String {
    if cfg!(target_os = "windows") {
        return match std::process::Command::new("cmd")
            .args(vec!["/C", cmd])
            .output()
        {
            Ok(o) => String::from_utf8_lossy(&o.stdout).into_owned(),
            Err(_) => String::new(),
        };
    }
    return match std::process::Command::new("sh")
        .args(vec!["-c", cmd])
        .output()
    {
        Ok(o) => String::from_utf8_lossy(&o.stdout).into_owned(),
        Err(_) => String::new(),
    };
}
pub fn split(s: &str, sep: &str) -> Vec<String> {
    return s.split(sep).map(|p| p.to_string()).collect();
}
pub fn join(parts: Vec<String>, sep: &str) -> String {
    return parts.join(sep);
}
pub fn to_int(s: &str) -> Option<i64> {
    return s.trim().parse::<i64>().ok();
}
pub fn to_float(s: &str) -> Option<f64> {
    return s.trim().parse::<f64>().ok();
}
pub fn rand_int(min: i64, max: i64) -> i64 {
    let mut x: u64 = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0xCAFEBABE);
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    let mut span: u64 = (max - min).max(1) as u64;
    return min + (x % span) as i64;
}


