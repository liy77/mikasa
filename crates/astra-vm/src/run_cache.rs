//! Compiled images of `mikasa run`, kept so that an unchanged program starts at once.
//! An entry holds what the compilation looked at (sources by hash, and which candidates
//! existed); any difference compiles again. Only complete, successful compilations are kept.
#![forbid(unsafe_code)]

use crate::native::{NativeArtifact, Target};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

const MAGIC: &[u8; 8] = b"MIKRUN1\n";
/// Entries kept, newest first, and for how long.
const KEEP: usize = 64;
const KEEP_FOR: Duration = Duration::from_secs(60 * 60 * 24 * 30);

type Hash = [u8; 32];

/// Everything outside the compiler that an image depends on.
#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
pub(crate) struct Inputs {
    pub reads: Vec<(PathBuf, Hash)>,
    pub probes: Vec<(PathBuf, bool)>,
    pub canonical: Vec<(PathBuf, Option<PathBuf>)>,
}

impl Inputs {
    fn current(&self) -> bool {
        self.probes.iter().all(|(p, was)| p.is_file() == *was)
            && self
                .canonical
                .iter()
                .all(|(p, was)| p.canonicalize().ok() == *was)
            && self
                .reads
                .iter()
                .all(|(p, was)| fs::read(p).is_ok_and(|now| hash(&now) == *was))
    }
}

pub(crate) fn hash(bytes: &[u8]) -> Hash {
    Sha256::digest(bytes).into()
}

/// Where one program is kept: a name made of the compiler, the target and the program's path.
pub(crate) struct Place {
    file: PathBuf,
}

impl Place {
    /// None when the cache is off or has nowhere to live; the program then just compiles.
    pub(crate) fn of(source: &Path, target: Target, service: bool) -> Option<Self> {
        if std::env::var_os("MIKASA_NO_RUN_CACHE").is_some() {
            return None;
        }
        let compiler = std::env::current_exe().ok()?;
        let about = fs::metadata(&compiler).ok()?;
        let built = about
            .modified()
            .ok()?
            .duration_since(SystemTime::UNIX_EPOCH)
            .ok()?;
        let mut key = Sha256::new();
        for part in [
            compiler.as_os_str().as_encoded_bytes(),
            &about.len().to_le_bytes(),
            &built.as_nanos().to_le_bytes(),
            std::env::current_dir().ok()?.as_os_str().as_encoded_bytes(),
            source.as_os_str().as_encoded_bytes(),
            &[u8::from(target == Target::WindowsX64), u8::from(service)],
        ] {
            key.update((part.len() as u64).to_le_bytes());
            key.update(part);
        }
        let name = format!("{:x}.run", key.finalize());
        Some(Self {
            file: crate::wasm::cache_dir().ok()?.join("run").join(name),
        })
    }

    /// The kept image, when nothing it was made from changed and the file is whole.
    pub(crate) fn load(&self) -> Option<NativeArtifact> {
        let mut all = fs::read(&self.file).ok()?;
        let head = all.get(..48)?;
        if &head[..8] != MAGIC {
            return None;
        }
        let about = usize::try_from(u64::from_le_bytes(head[40..48].try_into().ok()?)).ok()?;
        if all[8..40] != hash(&all[40..]) {
            return None;
        }
        let image = 48usize.checked_add(about)?;
        let (inputs, has_service): (Inputs, bool) =
            bincode::deserialize(all.get(48..image)?).ok()?;
        if !inputs.current() {
            return None;
        }
        all.drain(..image);
        Some(NativeArtifact {
            bytes: all,
            has_service,
        })
    }

    /// Keeps an image. Failing to is not an error: the next run compiles again.
    pub(crate) fn store(&self, inputs: &Inputs, artifact: &NativeArtifact) {
        let _ = self.write(inputs, artifact);
    }

    fn write(&self, inputs: &Inputs, artifact: &NativeArtifact) -> Option<()> {
        let about = bincode::serialize(&(inputs, artifact.has_service)).ok()?;
        let mut all = Vec::with_capacity(48 + about.len() + artifact.bytes.len());
        all.extend_from_slice(MAGIC);
        all.extend_from_slice(&[0; 32]);
        all.extend_from_slice(&(about.len() as u64).to_le_bytes());
        all.extend_from_slice(&about);
        all.extend_from_slice(&artifact.bytes);
        let sum = hash(&all[40..]);
        all[8..40].copy_from_slice(&sum);
        let dir = self.file.parent()?;
        let mut make = fs::DirBuilder::new();
        make.recursive(true);
        let mut open = fs::OpenOptions::new();
        open.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
            make.mode(0o700);
            open.mode(0o600);
        }
        make.create(dir).ok()?;
        // Whole or not at all, also when two runs finish together.
        let fresh = self
            .file
            .with_extension(format!("{}.new", std::process::id()));
        let wrote = open.open(&fresh).and_then(|mut f| f.write_all(&all));
        if wrote.and_then(|()| fs::rename(&fresh, &self.file)).is_err() {
            let _ = fs::remove_file(&fresh);
            return None;
        }
        sweep(dir);
        Some(())
    }
}

/// Removes old entries, and those beyond the newest `KEEP`.
fn sweep(dir: &Path) {
    let Ok(list) = fs::read_dir(dir) else { return };
    let mut kept: Vec<(SystemTime, PathBuf)> = list
        .flatten()
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .filter(|(_, p)| p.extension().is_some_and(|x| x == "run" || x == "new"))
        .collect();
    kept.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    let now = SystemTime::now();
    for (i, (at, path)) in kept.iter().enumerate() {
        if i >= KEEP || now.duration_since(*at).is_ok_and(|age| age > KEEP_FOR) {
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str) -> (PathBuf, Place) {
        let dir =
            std::env::temp_dir().join(format!("mikasa-run-cache-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("cache").join("one.run");
        (dir, Place { file })
    }
    fn image() -> NativeArtifact {
        NativeArtifact {
            bytes: vec![7; 5000],
            has_service: true,
        }
    }

    #[test]
    fn an_image_is_used_until_something_it_was_made_from_changes() {
        let (dir, place) = place("change");
        let source = dir.join("a.mika");
        let absent = dir.join("b.mika");
        fs::write(&source, "one").unwrap();
        let inputs = Inputs {
            reads: vec![(source.clone(), hash(b"one"))],
            probes: vec![(absent.clone(), false)],
            canonical: vec![(source.clone(), source.canonicalize().ok())],
        };
        assert!(place.load().is_none());
        place.store(&inputs, &image());
        let kept = place.load().expect("kept");
        assert!(kept.has_service && kept.bytes == image().bytes);
        // Another content, then the first one again.
        fs::write(&source, "two").unwrap();
        assert!(place.load().is_none());
        fs::write(&source, "one").unwrap();
        assert!(place.load().is_some());
        // A file that the import would now find first.
        fs::write(&absent, "").unwrap();
        assert!(place.load().is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_damaged_entry_is_never_run() {
        let (dir, place) = place("damage");
        place.store(&Inputs::default(), &image());
        let whole = fs::read(&place.file).unwrap();
        for at in [0, 10, 41, whole.len() - 1] {
            let mut bad = whole.clone();
            bad[at] ^= 1;
            fs::write(&place.file, bad).unwrap();
            assert!(place.load().is_none(), "byte {at}");
        }
        for len in [0, 20, 47, 60, whole.len() - 1] {
            fs::write(&place.file, &whole[..len]).unwrap();
            assert!(place.load().is_none(), "{len} bytes");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_the_newest_entries_stay() {
        let (dir, place) = place("sweep");
        let cache = place.file.parent().unwrap().to_path_buf();
        fs::create_dir_all(&cache).unwrap();
        for i in 0..KEEP + 5 {
            fs::write(cache.join(format!("{i}.run")), "x").unwrap();
        }
        fs::write(cache.join("notes.txt"), "mine").unwrap();
        place.store(&Inputs::default(), &image());
        assert_eq!(fs::read_dir(&cache).unwrap().count(), KEEP + 1);
        assert!(place.load().is_some() && cache.join("notes.txt").is_file());
        fs::remove_dir_all(dir).unwrap();
    }
}
