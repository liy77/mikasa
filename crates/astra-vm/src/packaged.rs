//! Programs compiled ahead of time and shipped with an app, for a computer without the compiler.
//! `mikasa build` writes them; `mikasa-rt` runs them with the native services they were made for.
use crate::native::Target;
use sha2::{Digest, Sha256};
use std::path::Path;

const MAGIC: &[u8; 8] = b"MIKAPKG1";
const HEAD: usize = 40;

fn host() -> Result<Target, String> {
    if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Ok(Target::WindowsX64)
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Ok(Target::LinuxX64)
    } else {
        Err("packaged programs require Windows x64 or Linux x86-64".into())
    }
}

/// The compiled form of `source` for this kind of computer.
pub fn compile(source: &Path) -> Result<Vec<u8>, String> {
    let image = crate::native_cli::service_artifact(
        source,
        host()?,
        crate::hosted_native_services::MAX_IMAGE,
    )?;
    let mut all = Vec::with_capacity(HEAD + image.len());
    all.extend_from_slice(MAGIC);
    all.extend_from_slice(&Sha256::digest(&image));
    all.extend_from_slice(&image);
    Ok(all)
}

/// The image inside a packaged program, when it is whole.
fn image(mut all: Vec<u8>) -> Result<Vec<u8>, String> {
    if all.len() <= HEAD || &all[..8] != MAGIC {
        return Err("not a packaged Mikasa program".into());
    }
    if all[8..HEAD] != Sha256::digest(&all[HEAD..])[..] {
        return Err("the packaged program is damaged".into());
    }
    all.drain(..HEAD);
    Ok(all)
}

/// Runs a packaged program. As with `run --services`, it has the rights of whoever starts it.
pub fn run(path: &Path, timeout: u64) -> Result<u8, String> {
    let all = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let bytes = image(all).map_err(|e| format!("{}: {e}", path.display()))?;
    crate::hosted_native_services::run_image(bytes, host()?, false, timeout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_whole_package_is_accepted() {
        let mut all = MAGIC.to_vec();
        all.extend_from_slice(&Sha256::digest(b"code"));
        all.extend_from_slice(b"code");
        assert_eq!(image(all.clone()).unwrap(), b"code");
        for at in [0, 9, all.len() - 1] {
            let mut bad = all.clone();
            bad[at] ^= 1;
            assert!(image(bad).is_err(), "byte {at}");
        }
        for len in [0, 8, HEAD, all.len() - 1] {
            assert!(image(all[..len].to_vec()).is_err(), "{len} bytes");
        }
    }
}
