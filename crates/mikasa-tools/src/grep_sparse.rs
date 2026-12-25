//! Speculative sparse search. Positional reads never move the stream cursor;
//! bounded candidate offsets permit an exact fallback before publishing output.
#![forbid(unsafe_code)]

use memchr::{memchr, memmem, memrchr};
use std::{
    fs::File,
    io::{self, BufWriter, Seek, Write},
    os::unix::fs::{FileExt, MetadataExt},
    sync::atomic::{AtomicBool, Ordering},
};

const READ_BLOCK: usize = 128 * 1024;
const LARGE_READ_BLOCK: usize = 512 * 1024;
const LARGE_FILE: u64 = 64 * 1024 * 1024;
const CANDIDATES: usize = 128;
const MAX_RECORD: u64 = 1024 * 1024;
const MAX_OUTPUT: usize = 2 * 1024 * 1024;

fn unchanged(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    a.dev() == b.dev()
        && a.ino() == b.ino()
        && a.len() == b.len()
        && a.mtime() == b.mtime()
        && a.mtime_nsec() == b.mtime_nsec()
        && a.ctime() == b.ctime()
        && a.ctime_nsec() == b.ctime_nsec()
}

fn stripe(
    file: &File,
    start: u64,
    end: u64,
    file_end: u64,
    read_block: usize,
    finder: &memmem::Finder<'_>,
    abort: &AtomicBool,
) -> Option<Vec<u64>> {
    let overlap = finder.needle().len().checked_sub(1)?;
    let mut buffer = Vec::new();
    buffer.try_reserve_exact(read_block + overlap).ok()?;
    buffer.resize(read_block + overlap, 0);
    let mut hits = Vec::new();
    let mut offset = start;
    while offset < end {
        if abort.load(Ordering::Relaxed) {
            return None;
        }
        let core = (end - offset).min(read_block as u64) as usize;
        let length = (file_end - offset).min((core + overlap) as u64) as usize;
        file.read_exact_at(&mut buffer[..length], offset).ok()?;
        for hit in finder.find_iter(&buffer[..length]) {
            if hit >= core {
                break;
            }
            if hits.len() >= CANDIDATES {
                abort.store(true, Ordering::Relaxed);
                return None;
            }
            hits.push(offset + hit as u64);
        }
        offset += core as u64;
    }
    Some(hits)
}

// Recover only lines containing candidate hits. Overlong records and excessive
// total output fall back to the original streaming reader without partial writes.
fn recover(
    file: &File,
    start: u64,
    end: u64,
    hits: impl Iterator<Item = u64>,
    finder: &memmem::Finder<'_>,
) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    let mut last_end = start;
    let mut scratch = [0u8; 8192];
    for hit in hits {
        if hit < last_end {
            continue;
        }
        let mut first = hit;
        while first > last_end {
            let n = (first - last_end).min(scratch.len() as u64) as usize;
            let at = first - n as u64;
            file.read_exact_at(&mut scratch[..n], at).ok()?;
            if let Some(i) = memrchr(b'\n', &scratch[..n]) {
                first = at + i as u64 + 1;
                break;
            }
            first = at;
            if hit - first > MAX_RECORD {
                return None;
            }
        }
        let mut last = hit;
        let mut terminated = false;
        while last < end {
            let n = (end - last).min(scratch.len() as u64) as usize;
            file.read_exact_at(&mut scratch[..n], last).ok()?;
            if let Some(i) = memchr(b'\n', &scratch[..n]) {
                last += i as u64;
                terminated = true;
                break;
            }
            last += n as u64;
            if last - first > MAX_RECORD {
                return None;
            }
        }
        let length = usize::try_from(last.checked_sub(first)?).ok()?;
        if length > MAX_RECORD as usize || output.len().checked_add(length + 1)? > MAX_OUTPUT {
            return None;
        }
        output.try_reserve(length + 1).ok()?;
        let begin = output.len();
        output.resize(begin + length, 0);
        file.read_exact_at(&mut output[begin..], first).ok()?;
        // A mutation can invalidate the candidate even if timestamps have
        // low granularity. Never emit a row that no longer matches.
        if finder.find(&output[begin..]).is_none() || output[begin..].contains(&b'\n') {
            return None;
        }
        if terminated && output.last() == Some(&b'\r') {
            output.pop();
        }
        output.push(b'\n');
        last_end = last.saturating_add(u64::from(terminated));
    }
    Some(output)
}

pub(super) fn scout(
    file: &File,
    pending: usize,
    finder: &memmem::Finder<'_>,
    out: &mut BufWriter<impl Write>,
) -> Option<io::Result<bool>> {
    let needle = finder.needle();
    if needle.is_empty()
        || needle.len() > 4096
        || needle.contains(&b'\r')
        || needle.contains(&b'\n')
    {
        return None;
    }
    let mut shared = file;
    let start = shared.stream_position().ok()?.checked_sub(pending as u64)?;
    let before = file.metadata().ok()?;
    let end = before.len();
    let remaining = end.checked_sub(start)?;
    // Bound thread startup and private buffers on medium-sized files.
    let max_cores = if remaining >= LARGE_FILE { 8 } else { 4 };
    let cores = std::thread::available_parallelism()
        .ok()?
        .get()
        .min(max_cores);
    if remaining < 8 * 1024 * 1024 || cores < 3 {
        return None;
    }
    let read_block = if remaining >= LARGE_FILE {
        LARGE_READ_BLOCK
    } else {
        READ_BLOCK
    };
    let abort = AtomicBool::new(false);
    let results = std::thread::scope(|scope| {
        let mut jobs = Vec::with_capacity(cores);
        let abort = &abort;
        for worker in 0..cores {
            let at = start + (remaining as u128 * worker as u128 / cores as u128) as u64;
            let stop = start + (remaining as u128 * (worker + 1) as u128 / cores as u128) as u64;
            let job = std::thread::Builder::new().spawn_scoped(scope, move || {
                stripe(file, at, stop, end, read_block, finder, abort)
            });
            match job {
                Ok(job) => jobs.push(job),
                Err(_) => {
                    abort.store(true, Ordering::Relaxed);
                    return None;
                }
            }
        }
        let mut results = Vec::with_capacity(cores);
        for job in jobs {
            results.push(job.join().ok()??);
        }
        Some(results)
    })?;
    let staged = recover(file, start, end, results.into_iter().flatten(), finder)?;
    // A growing/truncated/replaced file falls through before any output.
    // Ordinary streaming semantics remain the fallback for mutable files.
    if !unchanged(&before, &file.metadata().ok()?) {
        return None;
    }
    let matched = !staged.is_empty();
    Some(out.write_all(&staged).map(|_| matched))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufReader, SeekFrom};
    #[test]
    fn large_read_block_preserves_matches_at_block_boundaries() {
        let path =
            std::env::temp_dir().join(format!("mikasa-scout-large-block-{}", std::process::id()));
        struct Remove(std::path::PathBuf);
        impl Drop for Remove {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        let _remove = Remove(path.clone());
        let mut data = vec![b'x'; LARGE_READ_BLOCK * 2 + 9];
        let hits = [LARGE_READ_BLOCK - 2, LARGE_READ_BLOCK * 2 + 1];
        for &at in &hits {
            data[at..at + 4].copy_from_slice(b"WARN");
        }
        std::fs::write(&path, &data).unwrap();
        let file = File::open(&path).unwrap();
        let finder = memmem::Finder::new("WARN");
        let result = stripe(
            &file,
            0,
            data.len() as u64,
            data.len() as u64,
            LARGE_READ_BLOCK,
            &finder,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(result, hits.map(|x| x as u64));
    }
    #[test]
    fn scout_matches_cross_stripe_binary_crlf_and_unterminated_records() {
        let cores = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(8);
        if cores < 3 {
            return;
        }
        let path = std::env::temp_dir().join(format!("mikasa-scout-{}", std::process::id()));
        struct Remove(std::path::PathBuf);
        impl Drop for Remove {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        let _remove = Remove(path.clone());
        let mut data = vec![b'x'; 16 * 1024 * 1024 + 17];
        for i in (1023..data.len()).step_by(1024) {
            data[i] = b'\n';
        }
        for i in [READ_BLOCK - 2, data.len() / cores - 2, data.len() - 8] {
            data[i..i + 4].copy_from_slice(b"WARN");
        }
        data[100] = 0xff;
        data[1022] = b'\r';
        data[10..14].copy_from_slice(b"WARN");
        data[20..24].copy_from_slice(b"WARN");
        *data.last_mut().unwrap() = b'\r';
        std::fs::write(&path, &data).unwrap();
        let finder = memmem::Finder::new("WARN");
        let mut file = File::open(&path).unwrap();
        file.seek(SeekFrom::Start(17)).unwrap();
        let mut actual = BufWriter::new(Vec::new());
        assert!(scout(&file, 17, &finder, &mut actual).unwrap().unwrap());
        assert_eq!(file.stream_position().unwrap(), 17);
        let mut expected = Vec::new();
        super::super::each_literal_match(
            &mut BufReader::with_capacity(31, data.as_slice()),
            &finder,
            |line, _| {
                expected.extend_from_slice(line);
                expected.push(b'\n');
                Ok(true)
            },
        )
        .unwrap();
        assert_eq!(actual.into_inner().unwrap(), expected);
        // Dense candidate set and a single overlong hit must fall back before
        // publishing any bytes or changing the cursor.
        for data in [b"WARN\n".repeat(2_000_000), {
            let mut long = vec![b'x'; 9 * 1024 * 1024];
            long[100..104].copy_from_slice(b"WARN");
            long
        }] {
            std::fs::write(&path, data).unwrap();
            let mut file = File::open(&path).unwrap();
            let mut out = BufWriter::new(Vec::new());
            assert!(scout(&file, 0, &finder, &mut out).is_none());
            assert!(out.into_inner().unwrap().is_empty());
            assert_eq!(file.stream_position().unwrap(), 0);
        }
    }
}
