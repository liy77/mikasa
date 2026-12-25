// Protocol test double only: no GUI, no claim of native UI execution.
use std::{
    collections::BTreeMap,
    io::{self, BufRead, Write},
};
fn main() {
    let mut args = std::env::args_os().skip(1);
    assert_eq!(args.next().unwrap(), "--signal-bridge-v1");
    let source = std::fs::read_to_string(args.next().unwrap()).unwrap();
    assert!(args.next().is_none());
    let mode = std::env::var("MIKASA_SIGNAL_TEST_PROTOCOL").unwrap_or_default();
    if mode.starts_with("named") {
        assert!(source.contains("mut count = signal(4)"));
        assert!(source.contains("mut caption = signal("));
    } else {
        assert!(source.contains("mut mika_bridge_1 = signal(4)"));
        assert!(source.contains("Text(\"${mika_bridge_1}\")"));
        assert!(source.contains("Slider(bind: mika_bridge_1, min: -8, max: 8)"));
        assert!(source.contains("mut mika_bridge_2 = signal(-2147483648)"));
    }
    let backend = if cfg!(windows) {
        "win32"
    } else if cfg!(target_os = "macos") {
        "appkit"
    } else {
        "gtk3"
    };
    let mut out = io::stdout().lock();
    if mode == "incompatible" {
        writeln!(out, "__MIKASA_SIGNAL_READY__:2:{backend}").unwrap();
        out.flush().unwrap();
        return;
    }
    writeln!(out, "__MIKASA_SIGNAL_READY__:1:{backend}").unwrap();
    out.flush().unwrap();
    let mut state = BTreeMap::from([(1, 4), (2, i32::MIN), (3, 0)]);
    let mut strings = BTreeMap::from([(4, "c3a9".to_owned())]);
    for line in io::stdin().lock().lines() {
        let line = line.unwrap();
        let args: Vec<_> = line.split_ascii_whitespace().collect();
        let seq = args[1].parse::<i64>().unwrap();
        let id = if mode.starts_with("named") {
            match args[2] {
                "count" => 1,
                "caption" => 4,
                _ => -1,
            }
        } else {
            args[2].parse::<i32>().unwrap()
        };
        if matches!(args[0], "GETS" | "SETS" | "GETSN" | "SETSN") {
            if matches!(mode.as_str(), "no-string" | "named-int-only") {
                writeln!(out, "__MIKASA_SIGNAL_REPLY__:1:{seq}:-2:0").unwrap();
                out.flush().unwrap();
                continue;
            }
            if !mode.starts_with("named") {
                assert!(source.contains("mut mika_bridge_4 = signal(\"é\")"));
            }
            let (status, value) = match (args[0], strings.get_mut(&id)) {
                ("GETS" | "GETSN", Some(value)) => (0, value.clone()),
                ("SETS" | "SETSN", Some(value)) => {
                    *value = args.get(3).copied().unwrap_or("").to_owned();
                    (0, value.clone())
                }
                _ => (-2, String::new()),
            };
            writeln!(out, "__MIKASA_SIGNAL_SREPLY__:1:{seq}:{status}:{value}").unwrap();
            out.flush().unwrap();
            continue;
        }
        let (status, value) = match (args[0], state.get_mut(&id)) {
            ("GET" | "GETN", Some(v)) => (0, *v),
            ("SET" | "SETN", Some(v)) => {
                let new = args[3].parse::<i32>().unwrap();
                *v = new;
                (0, *v)
            }
            _ => (-2, 0),
        };
        let seq = if mode == "badseq" { seq + 1 } else { seq };
        writeln!(out, "__MIKASA_SIGNAL_REPLY__:1:{seq}:{status}:{value}").unwrap();
        out.flush().unwrap();
    }
}
