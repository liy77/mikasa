//! Permissions belong to the host process, never to a guest-provided executable.
//! Queries have no UI side effects. Requests use fixed destinations only.
const INVALID: i64 = -1;
const UNSUPPORTED: i64 = -11;
#[cfg(any(windows, target_os = "macos"))]
const FAILED: i64 = -5;
#[cfg(any(windows, target_os = "macos"))]
const OPENED: i64 = 2;

pub(crate) fn invoke(request: bool, args: [i64; 4]) -> i64 {
    let [kind @ 1..=10, 0, 0, 0] = args else {
        return INVALID;
    };
    platform(kind, request)
}

#[cfg(windows)]
fn platform(kind: i64, request: bool) -> i64 {
    use std::{ffi::OsStr, os::windows::ffi::OsStrExt, ptr::null};
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn IsUserAnAdmin() -> i32;
        fn ShellExecuteW(
            hwnd: isize,
            op: *const u16,
            file: *const u16,
            args: *const u16,
            cwd: *const u16,
            show: i32,
        ) -> isize;
    }
    fn wide(value: &OsStr) -> Vec<u16> {
        value.encode_wide().chain([0]).collect()
    }
    let launch = |verb: &str, file: &OsStr, params: Option<&[u16]>| {
        // All strings live through the synchronous call. No guest string is
        // parsed as a verb, command, executable name or URI.
        let code = unsafe {
            ShellExecuteW(
                0,
                wide(verb.as_ref()).as_ptr(),
                wide(file).as_ptr(),
                params.map_or(null(), |p| p.as_ptr()),
                null(),
                1,
            )
        };
        match code {
            33.. => OPENED,
            5 => 0,
            _ => FAILED,
        }
    };
    if kind == 1 {
        // SAFETY: no pointers, reads membership in the current access token.
        if unsafe { IsUserAnAdmin() } != 0 {
            return 1;
        }
        if !request {
            return 0;
        }
        let Ok(exe) = std::env::current_exe() else {
            return FAILED;
        };
        let mut params = Vec::new();
        for arg in std::env::args_os().skip(1) {
            quote_arg(arg.encode_wide(), &mut params);
        }
        params.push(0);
        if params.len() > 32767 {
            return INVALID;
        }
        return launch("runas", exe.as_os_str(), Some(&params));
    }
    if !request {
        return UNSUPPORTED;
    }
    let uri = match kind {
        2 => "windowsdefender://network",
        3 => "ms-settings:privacy-webcam",
        4 => "ms-settings:privacy-microphone",
        5 => "ms-settings:privacy-location",
        6 => "ms-settings:notifications",
        7 => "ms-settings:privacy-broadfilesystemaccess",
        _ => return UNSUPPORTED,
    };
    launch("open", uri.as_ref(), None)
}

// Preserve argument boundaries, including embedded quotes and trailing slashes.
// ShellExecuteW receives a parameter string, not a shell command.
#[cfg(any(windows, test))]
fn quote_arg(arg: impl Iterator<Item = u16>, out: &mut Vec<u16>) {
    if !out.is_empty() {
        out.push(32);
    }
    out.push(34);
    let mut slashes = 0;
    for c in arg {
        if c == 92 {
            slashes += 1;
            continue;
        }
        out.extend(std::iter::repeat_n(
            92,
            if c == 34 { slashes * 2 + 1 } else { slashes },
        ));
        out.push(c);
        slashes = 0;
    }
    out.extend(std::iter::repeat_n(92, slashes * 2));
    out.push(34);
}

#[cfg(target_os = "macos")]
fn platform(kind: i64, request: bool) -> i64 {
    use std::{ffi::c_void, ptr};
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGPreflightScreenCaptureAccess() -> bool;
        fn CGRequestScreenCaptureAccess() -> bool;
        fn CGPreflightListenEventAccess() -> bool;
        fn CGRequestListenEventAccess() -> bool;
    }
    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrusted() -> u8;
        fn AXIsProcessTrustedWithOptions(options: *const c_void) -> u8;
        static kAXTrustedCheckOptionPrompt: *const c_void;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFBooleanTrue: *const c_void;
        fn CFDictionaryCreate(
            allocator: *const c_void,
            keys: *const *const c_void,
            values: *const *const c_void,
            count: isize,
            keys_cb: *const c_void,
            values_cb: *const c_void,
        ) -> *const c_void;
        fn CFRelease(object: *const c_void);
    }
    // SAFETY: framework-owned constants outlive this temporary dictionary.
    // TCC may require an app restart. Only a positive preflight means granted.
    unsafe {
        match kind {
            8 => {
                if CGPreflightScreenCaptureAccess() {
                    return 1;
                }
                if !request {
                    return 0;
                }
                return if CGRequestScreenCaptureAccess() { 1 } else { 3 };
            }
            9 => {
                if AXIsProcessTrusted() != 0 {
                    return 1;
                }
                if !request {
                    return 0;
                }
                let dict = CFDictionaryCreate(
                    ptr::null(),
                    &kAXTrustedCheckOptionPrompt,
                    &kCFBooleanTrue,
                    1,
                    ptr::null(),
                    ptr::null(),
                );
                if dict.is_null() {
                    return FAILED;
                }
                let trusted = AXIsProcessTrustedWithOptions(dict);
                CFRelease(dict);
                return if trusted != 0 { 1 } else { 3 };
            }
            10 => {
                if CGPreflightListenEventAccess() {
                    return 1;
                }
                if !request {
                    return 0;
                }
                return if CGRequestListenEventAccess() { 1 } else { 3 };
            }
            _ => {}
        }
    }
    if !request {
        return UNSUPPORTED;
    }
    let panel = match kind {
        2 => "com.apple.preference.security?Firewall",
        3 => "com.apple.preference.security?Privacy_Camera",
        4 => "com.apple.preference.security?Privacy_Microphone",
        5 => "com.apple.preference.security?Privacy_LocationServices",
        6 => "com.apple.preference.notifications",
        7 => "com.apple.preference.security?Privacy_AllFiles",
        _ => return UNSUPPORTED,
    };
    match std::process::Command::new("/usr/bin/open")
        .arg(format!("x-apple.systempreferences:{panel}"))
        .status()
    {
        Ok(s) if s.success() => OPENED,
        _ => FAILED,
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn platform(kind: i64, _request: bool) -> i64 {
    #[cfg(unix)]
    if kind == 1 {
        // SAFETY: no arguments, no side effects.
        return i64::from(unsafe { libc::geteuid() } == 0);
    }
    let _ = kind;
    UNSUPPORTED
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn queries_never_launch_ui() {
        for kind in 1..=10 {
            assert!(matches!(
                invoke(false, [kind, 0, 0, 0]),
                0 | 1 | UNSUPPORTED
            ));
        }
        for args in [[0; 4], [11, 0, 0, 0], [1, 1, 0, 0], [-1, 0, 0, 0]] {
            assert_eq!(invoke(true, args), INVALID);
        }
    }
    #[test]
    fn windows_argument_boundaries() {
        let mut out = vec![];
        for arg in ["", "two words", "a\"b", "path\\"] {
            quote_arg(arg.encode_utf16(), &mut out);
        }
        assert_eq!(
            String::from_utf16(&out).unwrap(),
            r#""" "two words" "a\"b" "path\\""#
        );
    }
}
