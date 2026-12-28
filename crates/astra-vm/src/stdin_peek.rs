//! Readiness and binary reads for the same stdin stream (services 224/230).
//! A buffered std::io::Stdin read could prefetch bytes that PeekNamedPipe or
//! FIONREAD cannot see. For redirected input, read directly from the OS.
use std::io::{self, IsTerminal, Read};

#[cfg(windows)]
mod platform {
    use super::*;
    use std::{ffi::c_void, os::windows::io::AsRawHandle};
    const FILE_TYPE_DISK: u32 = 1;
    const FILE_TYPE_PIPE: u32 = 3;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetFileType(handle: *mut c_void) -> u32;
        fn PeekNamedPipe(
            pipe: *mut c_void,
            buffer: *mut c_void,
            size: u32,
            read: *mut u32,
            available: *mut u32,
            left: *mut u32,
        ) -> i32;
        fn ReadFile(
            handle: *mut c_void,
            buffer: *mut c_void,
            size: u32,
            read: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
    }
    fn closed_pipe(error: &io::Error) -> bool {
        // ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_PIPE_NOT_CONNECTED.
        matches!(error.raw_os_error(), Some(109 | 232 | 233))
    }
    pub(super) fn pending() -> i64 {
        let stdin = io::stdin();
        let handle = stdin.as_raw_handle();
        if stdin.is_terminal() {
            return 0;
        }
        match unsafe { GetFileType(handle) } {
            FILE_TYPE_DISK => 1, // File reads (including EOF) are ready.
            FILE_TYPE_PIPE => {
                let mut available = 0u32;
                let ok = unsafe {
                    PeekNamedPipe(
                        handle,
                        std::ptr::null_mut(),
                        0,
                        std::ptr::null_mut(),
                        &mut available,
                        std::ptr::null_mut(),
                    )
                };
                if ok != 0 {
                    i64::from(available)
                } else {
                    i64::from(closed_pipe(&io::Error::last_os_error()))
                }
            }
            _ => 0,
        }
    }
    pub(super) fn read(buf: &mut [u8]) -> io::Result<usize> {
        let stdin = io::stdin();
        let handle = stdin.as_raw_handle();
        if buf.is_empty() {
            return Ok(0);
        }
        if !matches!(
            unsafe { GetFileType(handle) },
            FILE_TYPE_PIPE | FILE_TYPE_DISK
        ) {
            return stdin.lock().read(buf);
        }
        let mut count = 0u32;
        let size = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        let ok = unsafe {
            ReadFile(
                handle,
                buf.as_mut_ptr().cast(),
                size,
                &mut count,
                std::ptr::null_mut(),
            )
        };
        if ok != 0 {
            return Ok(count as usize);
        }
        let error = io::Error::last_os_error();
        if closed_pipe(&error) {
            Ok(0)
        } else {
            Err(error)
        }
    }
}

#[cfg(unix)]
mod platform {
    use super::*;
    use std::os::fd::AsRawFd;
    pub(super) fn pending() -> i64 {
        let stdin = io::stdin();
        if stdin.is_terminal() {
            return 0;
        }
        let fd = stdin.as_raw_fd();
        let mut probe = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let ready = unsafe { libc::poll(&mut probe, 1, 0) };
        // Sample the byte count last. A write between FIONREAD and poll
        // used to be reported as a one-byte EOF notification.
        let mut count: libc::c_int = 0;
        if unsafe { libc::ioctl(fd, libc::FIONREAD, &mut count) } == 0 && count > 0 {
            return i64::from(count);
        }
        // HUP on an empty pipe (or a ready file at EOF) must wake the event
        // loop so its next read observes zero instead of spinning.
        i64::from(ready > 0 && probe.revents & (libc::POLLIN | libc::POLLHUP) != 0)
    }
    pub(super) fn read(buf: &mut [u8]) -> io::Result<usize> {
        let stdin = io::stdin();
        if stdin.is_terminal() {
            return stdin.lock().read(buf);
        }
        loop {
            let n = unsafe { libc::read(stdin.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
            if n >= 0 {
                return Ok(n as usize);
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
    }
}

#[cfg(not(any(windows, unix)))]
mod platform {
    use super::*;
    pub(super) fn pending() -> i64 {
        0
    }
    pub(super) fn read(buf: &mut [u8]) -> io::Result<usize> {
        io::stdin().lock().read(buf)
    }
}

pub(crate) fn pending() -> i64 {
    platform::pending()
}
pub(crate) fn read(buf: &mut [u8]) -> io::Result<usize> {
    platform::read(buf)
}
