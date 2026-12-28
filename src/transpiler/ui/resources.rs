//! Resources of a Windows program: its icon, its version and the data it carries.
#[cfg(all(windows, target_arch = "x86_64"))]
use std::path::Path;

pub enum Name {
    Id(u16),
    Text(&'static str),
}

pub struct Entry {
    kind: u16,
    name: Name,
    bytes: Vec<u8>,
}

const ICON: u16 = 3;
const DATA: u16 = 10;
const GROUP_ICON: u16 = 14;
const VERSION: u16 = 16;
/// The icon a MocidaUI window looks for in its program.
const APP_ICON: u16 = 101;

impl Entry {
    pub fn data(name: &'static str, bytes: Vec<u8>) -> Self {
        Self {
            kind: DATA,
            name: Name::Text(name),
            bytes,
        }
    }
}

/// An `.ico` file as the pictures and the group Windows expects in a program.
pub fn icon(ico: &[u8]) -> Result<Vec<Entry>, String> {
    let short = |at: usize| {
        ico.get(at..at + 2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
    };
    let long = |at: usize| {
        ico.get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    if short(0) != Some(0) || short(2) != Some(1) {
        return Err("not an .ico file".into());
    }
    let count = short(4)
        .filter(|n| (1..=64).contains(n))
        .ok_or("the icon has no pictures")?;
    let mut group = ico[..6].to_vec();
    let mut out = Vec::new();
    for i in 0..count {
        let at = 6 + usize::from(i) * 16;
        let picture = long(at + 8)
            .zip(long(at + 12))
            .and_then(|(size, from)| ico.get(from..from.checked_add(size)?))
            .ok_or("the icon is cut short")?;
        // The same description, with the picture's number in place of its position in the file.
        group.extend_from_slice(&ico[at..at + 12]);
        group.extend_from_slice(&(i + 1).to_le_bytes());
        out.push(Entry {
            kind: ICON,
            name: Name::Id(i + 1),
            bytes: picture.to_vec(),
        });
    }
    out.push(Entry {
        kind: GROUP_ICON,
        name: Name::Id(APP_ICON),
        bytes: group,
    });
    Ok(out)
}

/// One block of a version resource; its length comes first and it ends on four bytes.
fn block(key: &str, text: bool, value: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    fn pad(v: &mut Vec<u8>) {
        v.resize(v.len().next_multiple_of(4), 0);
    }
    let mut out = vec![0, 0];
    let size = if text { value.len() / 2 } else { value.len() };
    out.extend_from_slice(&(size as u16).to_le_bytes());
    out.extend_from_slice(&u16::from(text).to_le_bytes());
    out.extend(wide(key).iter().flat_map(|c| c.to_le_bytes()));
    pad(&mut out);
    out.extend_from_slice(value);
    for child in children {
        pad(&mut out);
        out.extend_from_slice(child);
    }
    let len = out.len() as u16;
    out[..2].copy_from_slice(&len.to_le_bytes());
    out
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// What the Task Manager and notifications call the program.
pub fn version(name: &str) -> Entry {
    let mut fixed = [0u32; 13];
    fixed[0] = 0xfeef_04bd;
    fixed[1] = 0x0001_0000;
    fixed[2] = 0x0001_0000; // 1.0
    fixed[4] = 0x0001_0000;
    fixed[6] = 0x3f;
    fixed[8] = 0x0004_0004; // Windows
    fixed[9] = 1; // a program
    let fixed: Vec<u8> = fixed.iter().flat_map(|v| v.to_le_bytes()).collect();
    let short: String = name.chars().take(200).collect();
    // Windows shows none of these when FileVersion is missing.
    let strings: Vec<Vec<u8>> = [
        ("FileDescription", short.as_str()),
        ("ProductName", &short),
        ("InternalName", &short),
        ("FileVersion", "1.0.0.0"),
        ("ProductVersion", "1.0.0.0"),
    ]
    .iter()
    .map(|(key, value)| {
        let value: Vec<u8> = wide(value).iter().flat_map(|c| c.to_le_bytes()).collect();
        block(key, true, &value, &[])
    })
    .collect();
    // Neutral language, Unicode.
    let table = block("000004b0", true, &[], &strings);
    let translation = block("Translation", false, &[0, 0, 0xb0, 0x04], &[]);
    let bytes = block(
        "VS_VERSION_INFO",
        false,
        &fixed,
        &[
            block("StringFileInfo", true, &[], &[table]),
            block("VarFileInfo", true, &[], &[translation]),
        ],
    );
    Entry {
        kind: VERSION,
        name: Name::Id(1),
        bytes,
    }
}

/// Adds the entries to the program at `path`; all of them or none.
#[cfg(all(windows, target_arch = "x86_64"))]
pub fn write(path: &Path, entries: &[Entry]) -> Result<(), String> {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn BeginUpdateResourceW(file: *const u16, delete: i32) -> *mut c_void;
        fn UpdateResourceW(
            update: *mut c_void,
            kind: *const u16,
            name: *const u16,
            language: u16,
            data: *const c_void,
            size: u32,
        ) -> i32;
        fn EndUpdateResourceW(update: *mut c_void, discard: i32) -> i32;
    }
    let problem = || {
        format!(
            "{}: resources: {}",
            path.display(),
            std::io::Error::last_os_error()
        )
    };
    // BeginUpdateResourceW can fail on relative paths with forward slashes.
    // Resolve exactly the file written by the packager, even outside the cwd.
    use std::os::windows::ffi::OsStrExt;
    let absolute = std::path::absolute(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let file: Vec<u16> = absolute.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: `file` is NUL-terminated; the handle is ended once, on both ways out.
    let update = unsafe { BeginUpdateResourceW(file.as_ptr(), 0) };
    if update.is_null() {
        return Err(problem());
    }
    for entry in entries {
        let text;
        let name = match entry.name {
            Name::Id(id) => usize::from(id) as *const u16,
            Name::Text(name) => {
                text = wide(name);
                text.as_ptr()
            }
        };
        // SAFETY: names are ids or NUL-terminated texts, and the data is copied by the call.
        let good = unsafe {
            UpdateResourceW(
                update,
                usize::from(entry.kind) as *const u16,
                name,
                0,
                entry.bytes.as_ptr().cast(),
                entry.bytes.len() as u32,
            )
        };
        if good == 0 {
            let said = problem();
            unsafe { EndUpdateResourceW(update, 1) };
            return Err(said);
        }
    }
    if unsafe { EndUpdateResourceW(update, 0) } == 0 {
        return Err(problem());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_icon_becomes_its_pictures_and_a_group() {
        let mut ico = vec![0, 0, 1, 0, 2, 0];
        for (side, size, at) in [(16u8, 3u32, 38u32), (0, 2, 41)] {
            ico.extend_from_slice(&[side, side, 0, 0, 1, 0, 32, 0]);
            ico.extend_from_slice(&size.to_le_bytes());
            ico.extend_from_slice(&at.to_le_bytes());
        }
        ico.extend_from_slice(b"abcde");
        let out = icon(&ico).unwrap();
        assert_eq!(
            out.iter().map(|e| e.kind).collect::<Vec<_>>(),
            [ICON, ICON, GROUP_ICON]
        );
        assert_eq!(
            (&out[0].bytes[..], &out[1].bytes[..]),
            (&b"abc"[..], &b"de"[..])
        );
        assert!(matches!(out[0].name, Name::Id(1)));
        assert!(matches!(out[1].name, Name::Id(2)));
        assert!(matches!(out[2].name, Name::Id(APP_ICON)));
        assert_eq!(out[2].bytes.len(), 6 + 2 * 14);
        assert_eq!((out[2].bytes[18], out[2].bytes[32]), (1, 2));
        assert!(icon(&ico[..40]).is_err() && icon(b"\x89PNG").is_err());
    }

    #[test]
    #[cfg(all(windows, target_arch = "x86_64"))]
    fn embeds_resources_at_a_relative_output_path() {
        let folder = format!("mikasa-resource-test-{}", std::process::id());
        std::fs::create_dir(&folder).unwrap();
        let file = format!("{folder}/app.new");
        std::fs::copy(std::env::current_exe().unwrap(), &file).unwrap();
        let result = write(
            Path::new(&file),
            &[Entry::data("MIKA_UI", b"view {}".to_vec())],
        );
        std::fs::remove_file(&file).unwrap();
        std::fs::remove_dir(&folder).unwrap();
        result.unwrap();
    }

    #[test]
    fn data_keeps_the_host_lookup_key_and_bytes() {
        let item = Entry::data("MIKA_UI", b"view {}".to_vec());
        assert!(matches!(item.name, Name::Text("MIKA_UI")));
        assert_eq!(item.kind, DATA);
        assert_eq!(item.bytes, b"view {}");
    }

    #[test]
    fn a_version_says_its_own_length() {
        let v = version("Olá").bytes;
        assert_eq!(usize::from(u16::from_le_bytes([v[0], v[1]])), v.len());
        let name: Vec<u8> = "Olá".encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
        assert!(v.windows(name.len()).any(|w| w == name));
    }
}
