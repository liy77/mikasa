//! Consent is granted for one selection, never for the full photo library.
#[cfg(not(any(target_os = "ios", target_os = "android")))]
mod desktop {
    use std::path::Path;
    use std::process::Command;

    #[cfg(windows)]
    fn command() -> Option<Command> {
        let exe = std::path::PathBuf::from(std::env::var_os("SystemRoot")?)
            .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        if !exe.is_file() {
            return None;
        }
        let mut cmd = Command::new(exe);
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-STA",
            "-Command",
            r#"
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
$dialog = New-Object System.Windows.Forms.OpenFileDialog
try {
    $dialog.InitialDirectory = [Environment]::GetFolderPath('MyPictures')
    $dialog.Filter = 'Images|*.png;*.jpg;*.jpeg;*.gif;*.webp;*.bmp;*.heic;*.avif;*.tif;*.tiff'
    if ($dialog.ShowDialog() -eq 'OK') {
        [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
        [Console]::Write($dialog.FileName)
    }
} catch [System.UnauthorizedAccessException] { exit 13 }
finally { $dialog.Dispose() }
"#,
        ]);
        Some(cmd)
    }

    #[cfg(target_os = "macos")]
    fn command() -> Option<Command> {
        let mut cmd = Command::new("/usr/bin/osascript");
        cmd.args([
            "-e",
            r#"try
return POSIX path of (choose file of type {"public.image"})
on error number -128
return ""
end try"#,
        ]);
        Some(cmd)
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    fn command() -> Option<Command> {
        if std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none() {
            return None;
        }
        for path in ["/usr/bin/zenity", "/usr/bin/kdialog"] {
            if Path::new(path).is_file() {
                let mut cmd = Command::new(path);
                if path.ends_with("zenity") {
                    cmd.args(["--file-selection", "--file-filter=Images | *.png *.jpg *.jpeg *.gif *.webp *.bmp *.heic *.avif *.tif *.tiff *.JPG *.PNG *.JPEG"]);
                } else {
                    cmd.args(["--getopenfilename", ".", "image/*"]);
                }
                return Some(cmd);
            }
        }
        None
    }

    pub fn available() -> bool {
        command().is_some()
    }

    pub fn pick() -> Result<String, i64> {
        let result = command().ok_or(-8i64)?.output().map_err(|_| -5i64)?;
        match result.status.code() {
            Some(0) => {}
            Some(1) if cfg!(target_os = "linux") && result.stderr.is_empty() => {
                return Ok(String::new())
            }
            Some(13) => return Err(-13),
            _ => return Err(-5),
        }
        let mut path = String::from_utf8(result.stdout).map_err(|_| -10i64)?;
        if !cfg!(windows) && path.ends_with('\n') {
            path.pop();
        }
        if !path.is_empty() {
            if !Path::new(&path).is_absolute() {
                return Err(-5);
            }
            std::fs::File::open(&path).map_err(|e| {
                if e.kind() == std::io::ErrorKind::PermissionDenied {
                    -13i64
                } else {
                    -5i64
                }
            })?;
        }
        Ok(path)
    }
}

#[cfg(not(any(target_os = "ios", target_os = "android", target_os = "macos")))]
pub use desktop::{available, pick};

#[cfg(target_os = "macos")]
pub fn available() -> bool {
    mobile::available() || desktop::available()
}

#[cfg(target_os = "macos")]
pub fn pick() -> Result<String, i64> {
    if mobile::available() {
        mobile::pick()
    } else {
        desktop::pick()
    }
}

#[cfg(any(target_os = "ios", target_os = "android", target_os = "macos"))]
mod mobile {
    use std::sync::OnceLock;
    type Picker = unsafe extern "C" fn(*mut u8, usize) -> i32;
    static PICKER: OnceLock<Picker> = OnceLock::new();

    /// The application registers a process-lifetime callback at startup.
    #[no_mangle]
    pub extern "C" fn mikasa_register_image_picker(callback: Picker) -> bool {
        PICKER.set(callback).is_ok()
    }
    pub fn available() -> bool {
        PICKER.get().is_some()
    }
    pub fn pick() -> Result<String, i64> {
        let callback = PICKER.get().ok_or(-8i64)?;
        let mut bytes = vec![0u8; 32768];
        // SAFETY: the trusted host writes at most capacity bytes synchronously.
        // The pointer is not exposed to guest code or retained across calls.
        let n = unsafe { callback(bytes.as_mut_ptr(), bytes.len()) };
        if n < 0 {
            return Err(n.into());
        }
        if n as usize > bytes.len() {
            return Err(-6);
        }
        bytes.truncate(n as usize);
        String::from_utf8(bytes).map_err(|_| -10)
    }
}
#[cfg(any(target_os = "ios", target_os = "android"))]
pub use mobile::{available, pick};
