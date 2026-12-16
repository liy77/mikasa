pub fn is_verbose() -> bool {
    std::env::var_os("CFORGE_VERBOSE").is_some_and(|value| value == "1")
}

#[macro_export]
macro_rules! vprint {
    ($($arg:tt)*) => {
        if $crate::cforge::vprint::is_verbose() {
            println!($($arg)*);
        }
    };
}
