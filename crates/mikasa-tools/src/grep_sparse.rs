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
const LARGE_READ_BLOCK: usize = 256 * 1024;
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
        for worker in 1..cores {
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
        // The caller searches the first stripe instead of idling while
        // another thread does the same work. This avoids one stack and
        // worker startup; ordered stripe results are unchanged.
        let stop = start + (remaining as u128 / cores as u128) as u64;
        let first = match stripe(file, start, stop, end, read_block, finder, abort) {
            Some(hits) => hits,
            None => {
                abort.store(true, Ordering::Relaxed);
                return None;
            }
        };
        let mut results = Vec::with_capacity(cores);
        results.push(first);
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

// For a stable, medium-to-large regular file, divide the input into disjoint
// complete-record ranges. Positional reads avoid passing each buffer through
// channels and a coordinator. Bound both record and staged output sizes;
// decline without moving the cursor or publishing output on any failure.
const PARTITION_MIN: u64 = 16 * 1024 * 1024;
const PARTITION_BLOCK: usize = 512 * 1024;
const PARTITION_OUTPUT: usize = 8 * 1024 * 1024;

fn after_record(file: &File, mut at: u64, end: u64) -> Option<u64> {
    use std::cmp::min;
    if at == 0 || at == end {
        return Some(at);
    }
    let mut previous = [0];
    file.read_exact_at(&mut previous, at - 1).ok()?;
    if previous[0] == b'\n' {
        return Some(at);
    }
    let limit = min(end, at.saturating_add(MAX_RECORD));
    let mut buffer = [0; 4096];
    while at < limit {
        let count = min(limit - at, buffer.len() as u64) as usize;
        file.read_exact_at(&mut buffer[..count], at).ok()?;
        if let Some(n) = memchr(b'\n', &buffer[..count]) {
            return Some(at + n as u64 + 1);
        }
        at += count as u64;
    }
    (at == end).then_some(end)
}

struct RangeReader<'a> {
    file: &'a File,
    at: u64,
    end: u64,
}
impl io::Read for RangeReader<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = (self.end - self.at).min(out.len() as u64) as usize;
        if n == 0 {
            return Ok(0);
        }
        self.file.read_exact_at(&mut out[..n], self.at)?;
        self.at += n as u64;
        Ok(n)
    }
}

fn partition(
    file: &File,
    start: u64,
    end: u64,
    finder: &memmem::Finder<'_>,
    abort: &AtomicBool,
) -> Option<Vec<u8>> {
    use super::{read_grep_chunk, GrepNext, GrepWork};
    let mut range = RangeReader {
        file,
        at: start,
        end,
    };
    let mut pending = Vec::new();
    let mut work = GrepWork::new(PARTITION_BLOCK)?;
    let mut output = Vec::new();
    loop {
        if abort.load(Ordering::Relaxed) {
            return None;
        }
        match read_grep_chunk(&mut range, &mut pending, work).ok()? {
            GrepNext::End => return Some(output),
            GrepNext::LongRecord(_) => return None,
            GrepNext::Ready(mut next, last) => {
                next.scan(finder);
                if output.len().checked_add(next.output.len())? > PARTITION_OUTPUT {
                    return None;
                }
                output.try_reserve(next.output.len()).ok()?;
                output.extend_from_slice(&next.output);
                if last {
                    return Some(output);
                }
                work = next;
            }
        }
    }
}

pub(super) fn parallel_regular(
    file: &File,
    finder: &memmem::Finder<'_>,
    out: &mut BufWriter<impl Write>,
) -> Option<io::Result<bool>> {
    let before = file.metadata().ok()?;
    let size = before.len();
    if !(PARTITION_MIN..=256 * 1024 * 1024).contains(&size) {
        return None;
    }
    let cores = std::thread::available_parallelism().ok()?.get().min(8);
    if cores < 3 {
        return None;
    }
    let mut shared = file;
    let start = shared.stream_position().ok()?;
    let remaining = size.checked_sub(start)?;
    if remaining < PARTITION_MIN {
        return None;
    }
    // Sample a bounded prefix with the same record scanner. Moderate
    // selection density benefits from independent ordered partitions;
    // very dense or sparse input keeps the streaming pipeline/scout,
    // which avoids staging unnecessary output. No sample is emitted.
    let mut sample = super::GrepWork::new(64 * 1024)?;
    file.read_exact_at(&mut sample.input, start).ok()?;
    sample.length = memrchr(b'\n', &sample.input)? + 1;
    sample.scan(finder);
    if sample.output.len() < sample.length / 32 || sample.output.len() > sample.length * 3 / 4 {
        return None;
    }
    // Compute every boundary once. Repeated boundaries (e.g. very long
    // records) legitimately produce empty ranges.
    let mut boundaries = Vec::with_capacity(cores + 1);
    boundaries.push(start);
    for i in 1..cores {
        let at = start + (remaining as u128 * i as u128 / cores as u128) as u64;
        boundaries.push(after_record(file, at, size)?);
    }
    boundaries.push(size);
    if boundaries.windows(2).any(|pair| pair[0] > pair[1]) {
        return None;
    }
    let abort = AtomicBool::new(false);
    let staged = std::thread::scope(|scope| {
        let mut jobs = Vec::with_capacity(cores);
        let abort = &abort;
        for bounds in boundaries.windows(2) {
            let (start, end) = (bounds[0], bounds[1]);
            match std::thread::Builder::new().spawn_scoped(scope, move || {
                let result = partition(file, start, end, finder, abort);
                if result.is_none() {
                    abort.store(true, Ordering::Relaxed);
                }
                result
            }) {
                Ok(job) => jobs.push(job),
                Err(_) => {
                    abort.store(true, Ordering::Relaxed);
                    return None;
                }
            }
        }
        let mut staged = Vec::with_capacity(cores);
        for job in jobs {
            staged.push(job.join().ok()??);
        }
        Some(staged)
    })?;
    if !unchanged(&before, &file.metadata().ok()?) {
        return None;
    }
    // The full regular file was searched. Preserve stream cursor semantics
    // even though the individual workers used positional reads.
    shared.seek(io::SeekFrom::Start(size)).ok()?;
    let selected = staged.iter().any(|bytes| !bytes.is_empty());
    Some((|| {
        for bytes in staged {
            out.write_all(&bytes)?;
        }
        Ok(selected)
    })())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufReader, SeekFrom};
    #[test]
    fn ordered_partitions_match_serial_binary_records_and_decline_overlong_input() {
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        if cores < 3 {
            return;
        }
        let path =
            std::env::temp_dir().join(format!("mikasa-grep-partitions-{}", std::process::id()));
        struct Remove(std::path::PathBuf);
        impl Drop for Remove {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        let _remove = Remove(path.clone());
        let mut data = Vec::new();
        let mut expected = Vec::new();
        // Unequal byte lengths put selected and unselected records across
        // both partition and read-block boundaries. Include NUL, non-UTF8,
        // multiple occurrences per line, CRLF and a final bare CR.
        for index in 0..300_000 {
            let selected = index % 5 == 0;
            let start = data.len();
            data.extend_from_slice(if selected {
                b"MATCH MATCH"
            } else {
                b"other bytes"
            });
            data.extend_from_slice(&[0, 255]);
            data.resize(data.len() + 20 + index % 57, b'x');
            if selected {
                expected.extend_from_slice(&data[start..]);
                expected.push(b'\n');
            }
            if index % 3 == 0 {
                data.push(b'\r');
            }
            data.push(b'\n');
        }
        data.extend_from_slice(b"MATCH final\r");
        expected.extend_from_slice(b"MATCH final\r\n");
        assert!(data.len() as u64 >= PARTITION_MIN);
        std::fs::write(&path, &data).unwrap();
        let mut file = File::open(&path).unwrap();
        let mut out = BufWriter::new(Vec::new());
        let finder = memmem::Finder::new("MATCH");
        assert!(parallel_regular(&file, &finder, &mut out).unwrap().unwrap());
        assert_eq!(file.stream_position().unwrap(), data.len() as u64);
        assert_eq!(out.into_inner().unwrap(), expected);

        // A range too long for the worker must decline, without modifying
        // the sequential reader or emitting partial output.
        let mut data = b"MATCH\nother\n".repeat(200_000);
        data.extend(std::iter::repeat_n(b'x', PARTITION_BLOCK * 2));
        data.push(b'\n');
        data.extend(b"other bytes\n".repeat(1_400_000));
        std::fs::write(&path, &data).unwrap();
        let mut file = File::open(&path).unwrap();
        let mut out = BufWriter::new(Vec::new());
        let abort = AtomicBool::new(false);
        assert!(partition(&file, 0, data.len() as u64, &finder, &abort).is_none());
        assert!(parallel_regular(&file, &finder, &mut out).is_none());
        assert!(out.into_inner().unwrap().is_empty());
        assert_eq!(file.stream_position().unwrap(), 0);
    }

    #[test]
    fn large_no_match_scout_preserves_cursor_and_emits_nothing() {
        if std::thread::available_parallelism().map_or(1, usize::from) < 3 {
            return;
        }
        let path =
            std::env::temp_dir().join(format!("mikasa-scout-no-match-{}", std::process::id()));
        struct Remove(std::path::PathBuf);
        impl Drop for Remove {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        let _remove = Remove(path.clone());
        // Sparse all-zero regular file: exercise the large-file positional
        // path without having to allocate file-sized test data.
        File::create(&path)
            .unwrap()
            .set_len(LARGE_FILE + 4097)
            .unwrap();
        let mut file = File::open(&path).unwrap();
        file.seek(SeekFrom::Start(17)).unwrap();
        let mut output = BufWriter::new(Vec::new());
        let finder = memmem::Finder::new("not present");
        assert!(!scout(&file, 17, &finder, &mut output).unwrap().unwrap());
        assert_eq!(file.stream_position().unwrap(), 17);
        assert!(output.into_inner().unwrap().is_empty());
    }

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
