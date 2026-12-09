//! Args forwarded from `astra run <file> [--] …` into Mikasa `args()`.

use std::sync::Mutex;

struct State {
    set: bool,
    args: Vec<String>,
}

static SCRIPT_ARGS: Mutex<State> = Mutex::new(State {
    set: false,
    args: Vec::new(),
});

/// Store the trailing argv for the current `astra run` invocation.
/// Always call this from `astra run`, even with an empty list.
pub fn set(args: Vec<String>) {
    let mut g = SCRIPT_ARGS.lock().unwrap();
    g.set = true;
    g.args = args;
}

/// Whether [`set`] was called for this process.
pub fn is_set() -> bool {
    SCRIPT_ARGS.lock().unwrap().set
}

/// Mikasa-visible program arguments (does **not** include `astra` or the script path).
pub fn get() -> Vec<String> {
    SCRIPT_ARGS.lock().unwrap().args.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_marks_and_returns_args() {
        set(vec!["detect".into(), "--verbose".into()]);
        assert!(is_set());
        assert_eq!(get(), vec!["detect", "--verbose"]);
        set(vec![]);
        assert!(is_set());
        assert!(get().is_empty());
    }
}
