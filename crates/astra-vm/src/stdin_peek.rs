//! How many bytes stdin can hand over without blocking (service 230).

#[cfg(windows)]
pub(crate) fn pending() -> i64 {
    use std::io::IsTerminal;
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    extern "system" {
        fn PeekNamedPipe(
            pipe: *mut std::ffi::c_void,
            buffer: *mut std::ffi::c_void,
            size: u32,
            read: *mut u32,
            available: *mut u32,
            left: *mut u32,
        ) -> i32;
    }
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        return 0;
    }
    let mut available = 0u32;
    let ok = unsafe {
        PeekNamedPipe(
            stdin.as_raw_handle(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            &mut available,
            std::ptr::null_mut(),
        )
    };
    // A closed pipe makes the next read return EOF; the reader loop stops on that.
    if ok == 0 { 0 } else { i64::from(available) }
}

#[cfg(unix)]
pub(crate) fn pending() -> i64 {
    use std::os::fd::AsRawFd;
    let mut count: libc::c_int = 0;
    let ok = unsafe { libc::ioctl(std::io::stdin().as_raw_fd(), libc::FIONREAD, &mut count) };
    if ok == 0 { i64::from(count) } else { 0 }
}

#[cfg(not(any(windows, unix)))]
pub(crate) fn pending() -> i64 {
    0
}
