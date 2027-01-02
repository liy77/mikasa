//! Streaming host-native text utility frontends. Deliberately bounded syntax:
//! the command names do not imply GNU awk or ripgrep option parity.
#![forbid(unsafe_code)]

use clap::Args;
use memchr::{memchr, memchr2, memchr_iter, memmem, memrchr};
use regex::bytes::{Regex, RegexBuilder};
use std::{
    fs::{self, File},
    io::{self, BufRead, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

const BLOCK_SIZE: usize = 128 * 1024;

#[path = "awk_parallel.rs"]
mod awk_parallel;
#[cfg(unix)]
#[path = "grep_sparse.rs"]
mod grep_sparse;

#[derive(Args, Debug, PartialEq, Eq)]
pub struct Grep {
    /// Pattern, interpreted literally unless -E is supplied.
    pattern: String,
    /// Files, directory trees, or - for stdin (default).
    paths: Vec<PathBuf>,
    /// Literal matching (default).
    #[arg(short = 'F', long, conflicts_with = "regex")]
    fixed_strings: bool,
    /// Enable regular-expression matching.
    #[arg(short = 'E', long)]
    regex: bool,
    /// Ignore case.
    #[arg(short = 'i', long)]
    ignore_case: bool,
    /// Invert selected lines.
    #[arg(short = 'v', long)]
    invert_match: bool,
    /// Prefix selected lines with their one-based line numbers.
    #[arg(short = 'n', long)]
    line_number: bool,
    /// Count selected lines rather than printing them.
    #[arg(short = 'c', long)]
    count: bool,
    /// Print no output; stop after a match.
    #[arg(short = 'q', long, conflicts_with = "count")]
    quiet: bool,
    /// Prefix each match even with one input file.
    #[arg(short = 'H', long, conflicts_with = "no_filename")]
    with_filename: bool,
    /// Don't prefix matches with filenames, even for multiple inputs.
    #[arg(long)]
    no_filename: bool,
    /// Include dot-prefixed files when traversing directories.
    #[arg(long)]
    hidden: bool,
    /// Skip files and directories with this name; repeat for more than one.
    #[arg(long, value_name = "NAME")]
    exclude: Vec<String>,
    /// Print only the parts that match, each on its own line.
    #[arg(short = 'o', long, conflicts_with_all = ["invert_match", "count"])]
    only_matching: bool,
    /// Print only the names of files with a selected line.
    #[arg(short = 'l', long, conflicts_with_all = ["count", "quiet", "only_matching"])]
    files_with_matches: bool,
    /// Lines to print after each selected one.
    #[arg(short = 'A', long, value_name = "N")]
    after_context: Option<usize>,
    /// Lines to print before each selected one.
    #[arg(short = 'B', long, value_name = "N")]
    before_context: Option<usize>,
    /// Lines to print around each selected one.
    #[arg(short = 'C', long, value_name = "N")]
    context: Option<usize>,
    /// Accepted for habit: directories are always searched in full.
    #[arg(short = 'r', long)]
    recursive: bool,
    /// Accepted for habit: input is searched as bytes, so binary files already are text.
    #[arg(short = 'a', long)]
    text: bool,
}

#[derive(Args)]
pub struct Awk {
    /// Literal field separator. A space collapses runs of space and tab.
    #[arg(short = 'F', long, default_value = " ")]
    separator: String,
    /// e.g. '{print $2}', '{print NR, NF, $1}', '/error/', '!/^#/ {print $1}' or '$2 ~ /x/'.
    program: String,
    /// Read files in order; - or no files reads stdin.
    files: Vec<PathBuf>,
}

// Borrow complete records directly from the read buffer; copy only a record
// spanning two read blocks. This removes all per-record heap traffic.
fn each_record(
    input: &mut dyn BufRead,
    mut visit: impl FnMut(&[u8], usize) -> io::Result<bool>,
) -> io::Result<()> {
    each_record_impl::<false>(input, |bytes, _, number| visit(bytes, number))
}

fn each_text_record(
    input: &mut dyn BufRead,
    mut visit: impl FnMut(&str, usize) -> io::Result<bool>,
) -> io::Result<()> {
    each_record_impl::<true>(input, |_, text, number| {
        visit(text.expect("text mode validates records"), number)
    })
}

fn utf8_error(error: std::str::Utf8Error) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}

fn each_record_impl<const TEXT: bool>(
    input: &mut dyn BufRead,
    mut visit: impl FnMut(&[u8], Option<&str>, usize) -> io::Result<bool>,
) -> io::Result<()> {
    let mut pending = Vec::new();
    let mut number = 0;
    loop {
        let bytes = input.fill_buf()?;
        if bytes.is_empty() {
            if !pending.is_empty() {
                let text = if TEXT {
                    Some(std::str::from_utf8(&pending).map_err(utf8_error)?)
                } else {
                    None
                };
                visit(&pending, text, number + 1)?;
            }
            return Ok(());
        }
        let consumed = bytes.len();
        // Validate a complete read block at once for text tools. Newlines
        // and CRLF are ASCII and cannot bisect a codepoint, so every borrowed
        // complete record can then be sliced safely as str. If the block
        // contains malformed UTF-8 or ends inside a character, validate its
        // complete rows individually to preserve partial-output/error semantics.
        let text_block = if TEXT {
            std::str::from_utf8(bytes).ok()
        } else {
            None
        };
        let mut start = 0;
        for end in memchr_iter(b'\n', bytes) {
            number += 1;
            if pending.is_empty() {
                let record = &bytes[start..end];
                let record = record.strip_suffix(b"\r").unwrap_or(record);
                let text = if TEXT {
                    Some(match text_block {
                        Some(block) => &block[start..start + record.len()],
                        None => std::str::from_utf8(record).map_err(utf8_error)?,
                    })
                } else {
                    None
                };
                if !visit(record, text, number)? {
                    return Ok(());
                }
            } else {
                pending.extend_from_slice(&bytes[start..end]);
                let record = pending.strip_suffix(b"\r").unwrap_or(&pending);
                let text = if TEXT {
                    Some(std::str::from_utf8(record).map_err(utf8_error)?)
                } else {
                    None
                };
                if !visit(record, text, number)? {
                    return Ok(());
                }
                pending.clear();
            }
            start = end + 1;
        }
        pending.extend_from_slice(&bytes[start..]);
        input.consume(consumed);
    }
}
// For literal, non-inverted searches where no line number is needed, scan an
// entire read block using SIMD-enabled memmem. Only inspect line boundaries
// for actual hits and the one pending cross-block record; skip unmatched
// lines without a matcher call per line.
fn each_literal_match(
    input: &mut dyn BufRead,
    finder: &memmem::Finder<'_>,
    mut visit: impl FnMut(&[u8], usize) -> io::Result<bool>,
) -> io::Result<()> {
    let mut pending = Vec::new();
    loop {
        let bytes = input.fill_buf()?;
        if bytes.is_empty() {
            if !pending.is_empty() && finder.find(&pending).is_some() {
                visit(&pending, 0)?;
            }
            return Ok(());
        }
        let consumed = bytes.len();
        let mut lines = bytes;
        if !pending.is_empty() {
            let Some(end) = memchr(b'\n', bytes) else {
                pending.extend_from_slice(bytes);
                input.consume(consumed);
                continue;
            };
            pending.extend_from_slice(&bytes[..end]);
            if finder.find(&pending).is_some()
                && !visit(pending.strip_suffix(b"\r").unwrap_or(&pending), 0)?
            {
                return Ok(());
            }
            pending.clear();
            lines = &bytes[end + 1..];
        }
        if let Some(last) = memrchr(b'\n', lines) {
            let complete = &lines[..=last];
            let mut offset = 0;
            while let Some(index) = finder.find(&complete[offset..]) {
                let hit = offset + index;
                let start =
                    memrchr(b'\n', &complete[offset..hit]).map_or(offset, |n| offset + n + 1);
                // The literal cannot contain a newline and this slice ends
                // with one, so the hit's enclosing line always has an end.
                let end = hit + memchr(b'\n', &complete[hit..]).expect("complete line");
                let record = &complete[start..end];
                if !visit(record.strip_suffix(b"\r").unwrap_or(record), 0)? {
                    return Ok(());
                }
                offset = end + 1;
            }
            pending.extend_from_slice(&lines[last + 1..]);
        } else {
            pending.extend_from_slice(lines);
        }
        input.consume(consumed);
    }
}

// Keep a small fixed number of buffers in flight for large files. A reader
// advances one descriptor in ordinary stream order, persistent workers scan
// borrowed complete records, and the caller writes completed chunks in order.
// No mmap, unsafe, repeated thread creation, or file-sized allocations.
const PIPE_MIN_FILE: u64 = 8 * 1024 * 1024;
const PIPE_BLOCK: usize = 512 * 1024;
const PIPE_MEDIUM_BLOCK: usize = 256 * 1024;
const PIPE_LARGE_FILE: u64 = 64 * 1024 * 1024;
const PIPE_WORKERS: usize = 4;
const PIPE_ADAPTIVE_FILE: u64 = 16 * 1024 * 1024;
const RAW_LITERAL_BLOCK: usize = 256 * 1024;
const PIPE_ENTER_DIVISOR: usize = 8;
const PIPE_ENTER_SAMPLE: usize = 640 * 1024;
const PIPE_LEAVE_DIVISOR: usize = 32;
const PIPE_LEAVE_STREAK: usize = 4;
const PIPE_MAX_SESSIONS: usize = 2;
// Observe a modest low-output sample before spawning a sparse scout.
// A single sparse prefix need not describe the rest of a regular file.
#[cfg(unix)]
const SCOUT_SAMPLE: usize = 1024 * 1024;

struct GrepWork {
    input: Vec<u8>,
    length: usize,
    output: Vec<u8>,
}
impl GrepWork {
    fn new(block: usize) -> Option<Self> {
        let mut input = Vec::new();
        let mut output = Vec::new();
        input.try_reserve_exact(block).ok()?;
        output.try_reserve_exact(block + 1).ok()?;
        input.resize(block, 0);
        Some(Self {
            input,
            length: 0,
            output,
        })
    }

    fn resize_input(&mut self, block: usize) {
        if block > self.input.len()
            && self
                .input
                .try_reserve_exact(block - self.input.len())
                .is_err()
        {
            return;
        }
        self.input.resize(block, 0);
    }

    fn scan(&mut self, finder: &memmem::Finder<'_>) {
        self.output.clear();
        let bytes = &self.input[..self.length];
        let mut offset = 0;
        // Consecutive matching records can be copied as a single run.
        // Flush before a gap or CRLF so the scanner keeps the exact line
        // normalization and arbitrary-byte semantics of the original.
        let mut run_start = 0;
        let mut run_end = 0;
        while let Some(index) = finder.find(&bytes[offset..]) {
            let hit = offset + index;
            let begin = if hit == offset || bytes[hit - 1] == b'\n' {
                hit
            } else {
                memrchr(b'\n', &bytes[offset..hit]).map_or(offset, |n| offset + n + 1)
            };
            if let Some(n) = memchr(b'\n', &bytes[hit..]) {
                let end = hit + n;
                if begin != run_end {
                    self.output.extend_from_slice(&bytes[run_start..run_end]);
                    run_start = begin;
                }
                if end > begin && bytes[end - 1] == b'\r' {
                    self.output.extend_from_slice(&bytes[run_start..end - 1]);
                    self.output.push(b'\n');
                    run_start = end + 1;
                }
                run_end = end + 1;
                offset = run_end;
            } else {
                self.output.extend_from_slice(&bytes[run_start..run_end]);
                self.output.extend_from_slice(&bytes[begin..]);
                self.output.push(b'\n');
                return;
            }
        }
        self.output.extend_from_slice(&bytes[run_start..run_end]);
    }
}

enum GrepNext {
    Ready(GrepWork, bool),
    End,
    LongRecord(Vec<u8>),
}

fn read_grep_chunk(
    file: &mut impl Read,
    pending: &mut Vec<u8>,
    mut work: GrepWork,
) -> io::Result<GrepNext> {
    // Adaptive workers may have different-sized input slots. If the pending
    // record cannot fit, preserve its exact bytes and use the ordinary scanner.
    if pending.len() >= work.input.len() {
        return Ok(GrepNext::LongRecord(std::mem::take(pending)));
    }
    let mut count = pending.len();
    work.input[..count].copy_from_slice(pending);
    pending.clear();
    while count < work.input.len() {
        let read = match file.read(&mut work.input[count..]) {
            Ok(n) => n,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        };
        if read == 0 {
            if count == 0 {
                return Ok(GrepNext::End);
            }
            work.length = count;
            return Ok(GrepNext::Ready(work, true));
        }
        count += read;
        if let Some(last) = memrchr(b'\n', &work.input[..count]) {
            work.length = last + 1;
            pending.extend_from_slice(&work.input[work.length..count]);
            return Ok(GrepNext::Ready(work, false));
        }
    }
    // Do not grow the pipeline's working buffers to handle an arbitrary
    // length record. Rejoin this exact unread prefix with the file and
    // continue with the original scanner after queued output is drained.
    work.input.truncate(count);
    Ok(GrepNext::LongRecord(work.input))
}

enum GrepStop {
    End,
    LongRecord(Vec<u8>),
    Error(io::Error),
}

type GrepChannel = (
    std::sync::mpsc::SyncSender<GrepWork>,
    std::sync::mpsc::Receiver<GrepWork>,
);

fn queue_grep_chunk(
    file: &mut impl Read,
    pending: &mut Vec<u8>,
    work: GrepWork,
    workers: &[GrepChannel],
    active: &mut std::collections::VecDeque<usize>,
    worker: usize,
) -> Option<GrepStop> {
    match read_grep_chunk(file, pending, work) {
        Ok(GrepNext::Ready(work, last)) => {
            if workers[worker].0.send(work).is_err() {
                return Some(GrepStop::Error(io::Error::other("grep worker stopped")));
            }
            active.push_back(worker);
            last.then_some(GrepStop::End)
        }
        Ok(GrepNext::End) => Some(GrepStop::End),
        Ok(GrepNext::LongRecord(prefix)) => Some(GrepStop::LongRecord(prefix)),
        Err(err) => Some(GrepStop::Error(err)),
    }
}

#[derive(Clone, Copy)]
enum PipelineProgress {
    Complete(bool),
    Resume(bool),
}

fn stream_literal_tail(
    file: &mut impl Read,
    prefix: Vec<u8>,
    finder: &memmem::Finder<'_>,
    out: &mut impl Write,
    mut selected: bool,
) -> io::Result<bool> {
    let source = std::io::Cursor::new(prefix).chain(file);
    each_literal_match(
        &mut BufReader::with_capacity(BLOCK_SIZE, source),
        finder,
        |record, _| {
            out.write_all(record)?;
            out.write_all(b"\n")?;
            selected = true;
            Ok(true)
        },
    )?;
    Ok(selected)
}

// All positive, unprefixed regular-file literal searches use one reusable
// sequential block first. Sparse searches and small files avoid thread and
// channel overhead. Dense output can benefit from the ordered worker pipeline;
// several consecutive sparse chunks drain it and return to sequential I/O.
// Both modes share the same scanner, descriptor and pending record bytes.
fn literal_regular_file(
    file: &mut File,
    finder: &memmem::Finder<'_>,
    out: &mut BufWriter<impl Write>,
) -> Option<io::Result<bool>> {
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() {
        return None;
    }
    #[cfg(unix)]
    if let Some(result) = grep_sparse::parallel_regular(file, finder, out) {
        return Some(result);
    }
    #[cfg(unix)]
    let scout = (metadata.len() >= PIPE_MIN_FILE)
        .then(|| file.try_clone().ok())
        .flatten();
    #[cfg(not(unix))]
    let scout: Option<File> = None;
    literal_stream(file, Some(metadata.len()), finder, out, scout.as_ref())
}

// Inspect a clone of the stdin descriptor, but continue reading the original
// buffered handle so any bytes already held by StdinLock are never discarded.
// Pipes/terminals retain sequential streaming; redirected regular files can
// use the same bounded adaptive worker path as explicit file arguments.
fn stdin_regular_size(stdin: &io::StdinLock<'_>) -> Option<u64> {
    #[cfg(unix)]
    let file = {
        use std::os::fd::AsFd;
        File::from(stdin.as_fd().try_clone_to_owned().ok()?)
    };
    #[cfg(windows)]
    let file = {
        use std::os::windows::io::AsHandle;
        File::from(stdin.as_handle().try_clone_to_owned().ok()?)
    };
    #[cfg(any(unix, windows))]
    {
        let metadata = file.metadata().ok()?;
        metadata.is_file().then_some(metadata.len())
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = stdin;
        None
    }
}

fn literal_stream(
    file: &mut impl Read,
    known_size: Option<u64>,
    finder: &memmem::Finder<'_>,
    out: &mut BufWriter<impl Write>,
    scout: Option<&File>,
) -> Option<io::Result<bool>> {
    let size = known_size.unwrap_or(RAW_LITERAL_BLOCK as u64);
    let max_block = if size < PIPE_MIN_FILE {
        128 * 1024
    } else {
        RAW_LITERAL_BLOCK
    };
    let block = (size.saturating_add(1).min(max_block as u64) as usize).max(4096);
    let mut work = GrepWork::new(block)?;
    let mut pending = Vec::new();
    // Ordinary pending records are short. Avoid allocating one additional
    // full read slot before the first byte of input.
    let max_threads = if size >= PIPE_MIN_FILE {
        std::thread::available_parallelism()
            .map_or(1, usize::from)
            .saturating_sub(1)
            .min(PIPE_WORKERS)
    } else {
        0
    };
    let mut parallel_allowed =
        known_size.is_some_and(|size| size >= PIPE_MIN_FILE) && max_threads >= 2;
    let mut sessions = 0;
    let mut selected = false;
    let mut dense_bytes = 0usize;
    #[cfg(unix)]
    let mut scouter = scout;
    #[cfg(unix)]
    let mut sparse_bytes = 0usize;
    Some(loop {
        let enter_parallel = match read_grep_chunk(file, &mut pending, work) {
            Err(err) => break Err(err),
            Ok(GrepNext::End) => break Ok(selected),
            Ok(GrepNext::Ready(mut next, last)) => {
                next.scan(finder);
                if !next.output.is_empty() {
                    selected = true;
                    if let Err(err) = out.write_all(&next.output) {
                        break Err(err);
                    }
                }
                if last {
                    break Ok(selected);
                }
                let dense = next.output.len() >= next.length.div_ceil(PIPE_ENTER_DIVISOR);
                dense_bytes = if dense {
                    dense_bytes.saturating_add(next.length)
                } else {
                    0
                };
                work = next;
                #[cfg(unix)]
                {
                    if dense {
                        sparse_bytes = 0;
                    } else {
                        sparse_bytes = sparse_bytes.saturating_add(work.length);
                    }
                    // Once a full large-file block is observed with very
                    // low selection density, start the positional scout
                    // sooner. Medium inputs retain the longer sample so
                    // short bursts do not trigger unnecessary workers.
                    let scout_sample = if size >= PIPE_LARGE_FILE {
                        RAW_LITERAL_BLOCK.saturating_sub(4096)
                    } else {
                        SCOUT_SAMPLE
                    };
                    if sparse_bytes >= scout_sample && size >= PIPE_MIN_FILE && max_threads >= 2 {
                        if let Some(scout) = scouter.take() {
                            if let Some(result) =
                                grep_sparse::scout(scout, pending.len(), finder, out)
                            {
                                break result.map(|hit| selected || hit);
                            }
                        }
                    }
                }
                // A brief burst can end before workers repay their startup
                // cost; sample sustained density when a sparse scout is available.
                parallel_allowed && dense && (scout.is_none() || dense_bytes >= PIPE_ENTER_SAMPLE)
            }
            Ok(GrepNext::LongRecord(prefix)) => {
                // The sequential block is smaller than worker blocks. Give a
                // larger pipeline slot the chance to finish the same record.
                if !parallel_allowed {
                    break stream_literal_tail(file, prefix, finder, out, selected);
                }
                pending = prefix;
                let Some(next) = GrepWork::new(block) else {
                    break stream_literal_tail(file, pending, finder, out, selected);
                };
                work = next;
                true
            }
        };
        if enter_parallel {
            sessions += 1;
            // At most two transitions per file avoid unbounded thread churn
            // when an input alternates between sparse and dense sections.
            let allow_resume = sessions < PIPE_MAX_SESSIONS;
            match pipelined_literal_file(
                file,
                finder,
                out,
                size,
                &mut pending,
                PipelinePolicy {
                    max_threads,
                    allow_resume,
                    leave_streak: if scout.is_some() {
                        1
                    } else {
                        PIPE_LEAVE_STREAK
                    },
                },
            ) {
                Some(Ok(PipelineProgress::Complete(hit))) => break Ok(selected || hit),
                Some(Ok(PipelineProgress::Resume(hit))) => {
                    selected |= hit;
                    dense_bytes = 0;
                    #[cfg(unix)]
                    {
                        scouter = scout;
                        // Resume already follows several low-output chunks.
                        sparse_bytes = SCOUT_SAMPLE;
                    }
                }
                Some(Err(err)) => break Err(err),
                None => parallel_allowed = false,
            }
            parallel_allowed &= allow_resume;
        }
    })
}

struct PipelinePolicy {
    max_threads: usize,
    allow_resume: bool,
    leave_streak: usize,
}

fn pipelined_literal_file(
    file: &mut impl Read,
    finder: &memmem::Finder<'_>,
    out: &mut BufWriter<impl Write>,
    size: u64,
    pending: &mut Vec<u8>,
    policy: PipelinePolicy,
) -> Option<io::Result<PipelineProgress>> {
    let PipelinePolicy {
        max_threads,
        allow_resume,
        leave_streak,
    } = policy;
    // Allocate and spawn the initial slots before reading; failure leaves
    // the original handle untouched for fallback.
    // Smaller chunks reduce coordination latency and keep medium-file
    // workers cache-local; larger chunks amortize I/O on long streams.
    let usual_block = if size < PIPE_LARGE_FILE {
        PIPE_MEDIUM_BLOCK
    } else {
        PIPE_BLOCK
    };
    // For larger files, start two workers and grow to the usual width as soon
    // as an actual chunk produces dense output. Lower-output scans tend to
    // be I/O-bound and benefit from fewer, larger reusable slots. This is a
    // scheduling decision only: every byte follows the original scanner.
    let adaptive = max_threads >= 3 && size >= PIPE_ADAPTIVE_FILE;
    let threads = if adaptive { 2 } else { max_threads };
    let mut block = usual_block.max(pending.len().saturating_add(1));
    let buffers = (0..threads)
        .map(|_| GrepWork::new(block))
        .collect::<Option<Vec<_>>>()?;
    pending
        .try_reserve_exact(PIPE_BLOCK.saturating_sub(pending.len()))
        .ok()?;

    std::thread::scope(|scope| {
        let mut workers = Vec::with_capacity(max_threads);
        let spawn_worker = || {
            let (send, recv) = std::sync::mpsc::sync_channel::<GrepWork>(1);
            let (done, result) = std::sync::mpsc::sync_channel(1);
            std::thread::Builder::new()
                .spawn_scoped(scope, move || {
                    while let Ok(mut work) = recv.recv() {
                        work.scan(finder);
                        if done.send(work).is_err() {
                            break;
                        }
                    }
                })
                .ok()?;
            Some((send, result))
        };
        for _ in 0..threads {
            workers.push(spawn_worker()?);
        }
        Some((|| -> io::Result<PipelineProgress> {
            out.flush()?;
            let out = out.get_mut();
            let mut active = std::collections::VecDeque::with_capacity(max_threads);
            let mut stop = None;
            for (index, work) in buffers.into_iter().enumerate() {
                stop = queue_grep_chunk(file, pending, work, &workers, &mut active, index);
                if stop.is_some() {
                    break;
                }
            }
            let mut selected = false;
            let mut widened = !adaptive;
            let mut low_streak = 0;
            let mut paused = false;
            while let Some(index) = active.pop_front() {
                let mut work = workers[index]
                    .1
                    .recv()
                    .map_err(|_| io::Error::other("grep worker stopped"))?;
                if !work.output.is_empty() {
                    selected = true;
                    out.write_all(&work.output)?;
                }
                if stop.is_none() && !paused {
                    if allow_resume && work.output.len() < work.length / PIPE_LEAVE_DIVISOR {
                        low_streak += 1;
                        if low_streak >= leave_streak {
                            // Drain all previously dispatched records in order.
                            // The pending prefix and file cursor are then ready
                            // for the same sequential scanner to resume.
                            paused = true;
                            continue;
                        }
                    } else {
                        low_streak = 0;
                    }
                    let widen = !widened && work.output.len() >= work.length / 2;
                    if widen {
                        widened = true;
                        block = usual_block;
                    } else if !widened {
                        block = PIPE_BLOCK;
                    }
                    // Keep sufficient space for a partial record left by a
                    // larger slot. A failed resize simply retains its buffer.
                    if adaptive {
                        work.resize_input(block.max(pending.len().saturating_add(1)));
                    }
                    stop = queue_grep_chunk(file, pending, work, &workers, &mut active, index);
                    if widen {
                        // Extra workers are optional; resource limits leave
                        // the existing pipeline running, without replaying
                        // any bytes or changing the order of queued records.
                        while stop.is_none() && workers.len() < max_threads {
                            let Some(work) =
                                GrepWork::new(block.max(pending.len().saturating_add(1)))
                            else {
                                break;
                            };
                            let Some(worker) = spawn_worker() else { break };
                            let index = workers.len();
                            workers.push(worker);
                            stop =
                                queue_grep_chunk(file, pending, work, &workers, &mut active, index);
                        }
                    }
                }
            }
            match stop {
                Some(GrepStop::Error(err)) => Err(err),
                Some(GrepStop::LongRecord(prefix)) => {
                    stream_literal_tail(file, prefix, finder, out, selected)
                        .map(PipelineProgress::Complete)
                }
                _ if paused => Ok(PipelineProgress::Resume(selected)),
                _ => Ok(PipelineProgress::Complete(selected)),
            }
        })())
    })
}

fn default_stdin(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    if paths.is_empty() {
        vec![PathBuf::from("-")]
    } else {
        paths
    }
}

fn open_records<R>(
    path: &Path,
    stdin: &io::Stdin,
    action: impl FnOnce(&mut dyn BufRead) -> io::Result<R>,
) -> io::Result<R> {
    if path == Path::new("-") {
        action(&mut stdin.lock())
    } else {
        action(&mut BufReader::with_capacity(BLOCK_SIZE, File::open(path)?))
    }
}

fn walk(
    path: &Path,
    hidden: bool,
    exclude: &[String],
    visit: &mut impl FnMut(&Path, Option<u64>) -> io::Result<bool>,
) -> io::Result<bool> {
    if path == Path::new("-") {
        return visit(path, None);
    }
    let metadata = fs::symlink_metadata(path)?;
    if metadata.is_file() {
        return visit(path, Some(metadata.len()));
    }
    if !metadata.is_dir() {
        return Ok(true); // Do not follow links or open named pipes.
    }
    let mut children = fs::read_dir(path)?.collect::<Result<Vec<_>, _>>()?;
    children.sort_unstable_by_key(|entry| entry.file_name());
    for child in children {
        let name = child.file_name();
        let name = name.to_string_lossy();
        if !hidden && name.starts_with('.') || exclude.iter().any(|skip| *skip == name) {
            continue;
        }
        if !walk(&child.path(), hidden, exclude, visit)? {
            return Ok(false);
        }
    }
    Ok(true)
}

const PREFILTER_LIMIT: u64 = 4 << 20;

/// Keeps, in order, the files that can hold the literal. Opening files one at
/// a time dominates a tree search; unreadable and large files are kept so the
/// ordinary path reports or streams them.
fn holding(
    files: Vec<(PathBuf, Option<u64>)>,
    finder: &memmem::Finder<'_>,
) -> Vec<(PathBuf, Option<u64>)> {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    if threads < 2 || files.len() < 16 {
        return files;
    }
    let next = AtomicUsize::new(0);
    let keep: Vec<_> = files.iter().map(|_| AtomicBool::new(true)).collect();
    std::thread::scope(|scope| {
        for _ in 0..threads.min(16) {
            scope.spawn(|| {
                let mut bytes = Vec::new();
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some((path, size)) = files.get(index) else {
                        break;
                    };
                    if size.is_none_or(|size| size > PREFILTER_LIMIT) {
                        continue;
                    }
                    bytes.clear();
                    let read = File::open(path).and_then(|mut file| file.read_to_end(&mut bytes));
                    if read.is_ok() && finder.find(&bytes).is_none() {
                        keep[index].store(false, Ordering::Relaxed);
                    }
                }
            });
        }
    });
    files
        .into_iter()
        .zip(keep)
        .filter_map(|(file, keep)| keep.into_inner().then_some(file))
        .collect()
}

// A binary-safe, case-sensitive literal does not require regex matching per
// line. regex's engine still supplies SIMD-accelerated search for complex
// patterns and Unicode-insensitive fixed strings.
enum Match<'a> {
    Literal(Box<memmem::Finder<'a>>),
    Regex(Regex),
}

impl Match<'_> {
    fn is_match(&self, record: &[u8]) -> bool {
        match self {
            Self::Literal(finder) => finder.find(record).is_some(),
            Self::Regex(regex) => regex.is_match(record),
        }
    }
    fn find(&self, record: &[u8]) -> Option<(usize, usize)> {
        match self {
            Self::Literal(finder) => finder
                .find(record)
                .map(|at| (at, at + finder.needle().len())),
            Self::Regex(regex) => regex.find(record).map(|m| (m.start(), m.end())),
        }
    }
}

fn pattern(options: &Grep) -> Result<Match<'_>, regex::Error> {
    if (options.fixed_strings || !options.regex) && !options.ignore_case {
        return Ok(Match::Literal(Box::new(memmem::Finder::new(
            options.pattern.as_bytes(),
        ))));
    }
    let expression = if options.regex {
        options.pattern.clone()
    } else {
        regex::escape(&options.pattern)
    };
    RegexBuilder::new(&expression)
        .case_insensitive(options.ignore_case)
        .build()
        .map(Match::Regex)
}

impl Grep {
    // A narrow, unambiguous literal invocation has no compiler or Clap
    // options to resolve. Any other shape (including --, bundled flags,
    // help, invalid pattern encodings or option-looking paths) goes through
    // the canonical parser unchanged. The engine and errors stay shared.
    pub(super) fn simple_args(args: &[std::ffi::OsString]) -> Option<Self> {
        let (fixed_strings, pattern, tail) = match args {
            [flag, pattern, tail @ ..] if flag == "-F" || flag == "--fixed-strings" => {
                (true, pattern, tail)
            }
            [pattern, tail @ ..] => (false, pattern, tail),
            [] => return None,
        };
        if tail.len() > 1 || pattern.as_encoded_bytes().starts_with(b"-") {
            return None;
        }
        let pattern = pattern.to_str()?.to_owned();
        let paths = match tail {
            [] => Vec::new(),
            [path]
                if !path.is_empty()
                    && (path == "-" || !path.as_encoded_bytes().starts_with(b"-")) =>
            {
                vec![PathBuf::from(path)]
            }
            _ => return None,
        };
        Some(Self {
            pattern,
            paths,
            fixed_strings,
            regex: false,
            ignore_case: false,
            invert_match: false,
            line_number: false,
            count: false,
            quiet: false,
            with_filename: false,
            no_filename: false,
            hidden: false,
            exclude: Vec::new(),
            only_matching: false,
            files_with_matches: false,
            after_context: None,
            before_context: None,
            context: None,
            recursive: false,
            text: false,
        })
    }
    /// The outputs that need more than whether a line matches: -o, -l and context.
    #[allow(clippy::too_many_arguments)]
    fn special(
        &self,
        matcher: &Match<'_>,
        file: &Path,
        prefixes: bool,
        (before, after): (usize, usize),
        separate: &mut bool,
        reader: &mut dyn BufRead,
        out: &mut impl Write,
    ) -> io::Result<bool> {
        let mut selected = false;
        // Lines that wait for a match after them, and how many still follow the last one.
        let mut waiting = std::collections::VecDeque::<(usize, Vec<u8>)>::new();
        let (mut follow, mut printed) = (0, 0);
        let label = |out: &mut dyn Write, line: usize, mark: char| -> io::Result<()> {
            if prefixes {
                write!(out, "{}{mark}", file.display())?;
            }
            if self.line_number {
                write!(out, "{line}{mark}")?;
            }
            Ok(())
        };
        each_record(reader, |record, line| {
            let hit = matcher.is_match(record) != self.invert_match;
            selected |= hit;
            if self.files_with_matches {
                if hit {
                    writeln!(out, "{}", file.display())?;
                }
                return Ok(!hit);
            }
            if self.only_matching {
                let mut at = 0;
                while let Some((start, end)) = matcher.find(&record[at..]) {
                    if end > start {
                        label(out, line, ':')?;
                        out.write_all(&record[at + start..at + end])?;
                        out.write_all(b"\n")?;
                    }
                    // An empty match still has to move on.
                    at += end.max(start + 1);
                    if at > record.len() {
                        break;
                    }
                }
                return Ok(true);
            }
            if hit {
                let first = waiting.front().map_or(line, |w| w.0);
                if *separate && first != printed + 1 {
                    out.write_all(b"--\n")?;
                }
                for (line, record) in waiting.drain(..) {
                    label(out, line, '-')?;
                    out.write_all(&record)?;
                    out.write_all(b"\n")?;
                }
                (follow, *separate) = (after, true);
            } else if follow > 0 {
                follow -= 1;
            } else {
                if before > 0 {
                    if waiting.len() == before {
                        waiting.pop_front();
                    }
                    waiting.push_back((line, record.to_vec()));
                }
                return Ok(true);
            }
            printed = line;
            label(out, line, if hit { ':' } else { '-' })?;
            out.write_all(record)?;
            out.write_all(b"\n")?;
            Ok(true)
        })?;
        Ok(selected)
    }

    pub fn run(self) -> ExitCode {
        if self.pattern.contains('\n') {
            eprintln!("grep: pattern must fit one record");
            return ExitCode::from(2);
        }
        let matcher = match pattern(&self) {
            Ok(matcher) => matcher,
            Err(err) => {
                eprintln!("grep: {err}");
                return ExitCode::from(2);
            }
        };
        let paths = default_stdin(self.paths.clone());
        let prefixes = !self.no_filename
            && (self.with_filename || paths.len() > 1 || paths.iter().any(|p| p.is_dir()));
        let stdin = io::stdin();
        let mut out = BufWriter::with_capacity(BLOCK_SIZE, io::stdout().lock());
        let mut selected = false;
        let mut error = false;
        let after = self.after_context.or(self.context).unwrap_or(0);
        let before = self.before_context.or(self.context).unwrap_or(0);
        let special = self.only_matching
            || self.files_with_matches
            || (after + before > 0 && !self.count && !self.quiet);
        let mut separate = false;
        for path in paths {
            let mut visit = |file: &Path, size: Option<u64>| {
                if special {
                    selected |= open_records(file, &stdin, |reader: &mut dyn BufRead| {
                        self.special(
                            &matcher,
                            file,
                            prefixes,
                            (before, after),
                            &mut separate,
                            reader,
                            &mut out,
                        )
                    })?;
                    return Ok(true);
                }
                let simple_output = !prefixes
                    && !self.line_number
                    && !self.invert_match
                    && !self.count
                    && !self.quiet
                    && !self.pattern.is_empty()
                    && !self.pattern.contains('\r');
                if simple_output && file == Path::new("-") {
                    if let Match::Literal(finder) = &matcher {
                        let mut reader = stdin.lock();
                        let known_size = stdin_regular_size(&reader);
                        if let Some(result) =
                            literal_stream(&mut reader, known_size, finder, &mut out, None)
                        {
                            selected |= result?;
                            return Ok(true);
                        }
                    }
                }
                let preopened = if simple_output && size.is_some() {
                    if let Match::Literal(finder) = &matcher {
                        let mut handle = File::open(file)?;
                        if let Some(result) = literal_regular_file(&mut handle, finder, &mut out) {
                            selected |= result?;
                            return Ok(true);
                        }
                        Some(handle)
                    } else {
                        None
                    }
                } else {
                    None
                };
                let mut count = 0_usize;
                let mut action = |reader: &mut dyn BufRead| {
                    let mut emit = |record: &[u8], line| {
                        selected = true;
                        count += 1;
                        if self.quiet {
                            return Ok(false);
                        }
                        if !self.count {
                            if prefixes {
                                write!(out, "{}:", file.display())?;
                            }
                            if self.line_number {
                                write!(out, "{line}:")?;
                            }
                            out.write_all(record)?;
                            out.write_all(b"\n")?;
                        }
                        Ok(true)
                    };
                    if let Match::Literal(finder) = &matcher {
                        if !self.invert_match
                            && !self.line_number
                            && !self.pattern.is_empty()
                            && !self.pattern.contains('\r')
                        {
                            return each_literal_match(reader, finder, emit);
                        }
                    }
                    each_record(reader, |record, line| {
                        if matcher.is_match(record) != self.invert_match {
                            emit(record, line)
                        } else {
                            Ok(true)
                        }
                    })
                };
                if let Some(handle) = preopened {
                    action(&mut BufReader::with_capacity(BLOCK_SIZE, handle))?;
                } else {
                    open_records(file, &stdin, action)?;
                }
                if self.count {
                    if prefixes {
                        write!(out, "{}:", file.display())?;
                    }
                    writeln!(out, "{count}")?;
                }
                Ok(!self.quiet || !selected)
            };
            // A count prints files without matches too, so none may be skipped.
            let prefilter = match &matcher {
                Match::Literal(finder)
                    if !self.invert_match
                        && !self.count
                        && !self.pattern.is_empty()
                        && !self.pattern.contains('\r')
                        && path.is_dir() =>
                {
                    Some(finder)
                }
                _ => None,
            };
            let result = if let Some(finder) = prefilter {
                let mut files = Vec::new();
                let walked = walk(&path, self.hidden, &self.exclude, &mut |file, size| {
                    files.push((file.to_path_buf(), size));
                    Ok(true)
                });
                holding(files, finder)
                    .into_iter()
                    .try_fold(true, |more, (file, size)| {
                        Ok::<_, io::Error>(more && visit(&file, size)?)
                    })
                    .and_then(|more| walked.map(|_| more))
            } else {
                walk(&path, self.hidden, &self.exclude, &mut visit)
            };
            match result {
                Ok(false) => break,
                Ok(true) => {}
                Err(err) if err.kind() == io::ErrorKind::BrokenPipe => return ExitCode::SUCCESS,
                Err(err) => {
                    eprintln!("grep: {}: {err}", path.display());
                    error = true;
                }
            }
        }
        match out.flush() {
            Ok(()) if error => ExitCode::from(2),
            Ok(()) if !selected => ExitCode::from(1),
            Ok(()) => ExitCode::SUCCESS,
            Err(err) if err.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("grep: stdout: {err}");
                ExitCode::from(2)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Projection {
    Field(usize),
    RecordNumber,
    FieldCount,
}

fn projection(program: &str) -> Result<Vec<Projection>, &'static str> {
    let body = program
        .trim()
        .strip_prefix('{')
        .and_then(|p| p.strip_suffix('}'))
        .ok_or("expected an awk field projection, e.g. '{print $2}'")?
        .trim();
    let body = body
        .strip_prefix("print")
        .filter(|body| body.is_empty() || body.starts_with(char::is_whitespace))
        .ok_or("only print projections are supported")?
        .trim()
        .trim_end_matches(';')
        .trim();
    if body.is_empty() {
        return Ok(vec![Projection::Field(0)]);
    }
    body.split(',')
        .map(|part| match part.trim() {
            "NR" => Ok(Projection::RecordNumber),
            "NF" => Ok(Projection::FieldCount),
            field => field
                .strip_prefix('$')
                .and_then(|field| field.parse().ok())
                .map(Projection::Field)
                .ok_or("print accepts $0, $N, NR or NF separated by commas"),
        })
        .collect()
}

/// `/regex/`, `!/regex/`, `$N ~ /regex/` or `$N !~ /regex/` before the action.
struct Filter {
    field: usize,
    regex: Regex,
    negate: bool,
}

impl Filter {
    fn accepts(&self, record: &str, separator: &str) -> bool {
        let text = match self.field {
            0 => record.as_bytes(),
            field => single_field(record, separator, field),
        };
        self.regex.is_match(text) != self.negate
    }
}

/// Splits a program into its pattern and its projections; a bare pattern prints the record.
fn program(source: &str) -> Result<(Option<Filter>, Vec<Projection>), String> {
    let mut rest = source.trim();
    if rest.starts_with('{') {
        return Ok((None, projection(rest)?));
    }
    let mut field = 0;
    let mut negate = false;
    if let Some(after) = rest.strip_prefix('$') {
        let end = after
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(after.len());
        field = after[..end]
            .parse()
            .map_err(|_| "expected a field number after $")?;
        rest = after[end..].trim_start();
        if let Some(after) = rest.strip_prefix("!~") {
            negate = true;
            rest = after.trim_start();
        } else {
            rest = rest
                .strip_prefix('~')
                .ok_or("expected ~ or !~ after the field")?
                .trim_start();
        }
    } else if let Some(after) = rest.strip_prefix('!') {
        negate = true;
        rest = after.trim_start();
    }
    let body = rest
        .strip_prefix('/')
        .ok_or("expected /regex/ or an awk field projection, e.g. '{print $2}'")?;
    let mut escaped = false;
    let end = body
        .char_indices()
        .find(|&(_, c)| {
            let closes = c == '/' && !escaped;
            escaped = c == '\\' && !escaped;
            closes
        })
        .map(|(at, _)| at)
        .ok_or("unterminated /regex/")?;
    let regex = Regex::new(&body[..end].replace("\\/", "/")).map_err(|err| err.to_string())?;
    let action = body[end + 1..].trim();
    let projections = if action.is_empty() {
        vec![Projection::Field(0)]
    } else {
        projection(action)?
    };
    let filter = Filter {
        field,
        regex,
        negate,
    };
    Ok((Some(filter), projections))
}

fn fields<'a>(record: &'a str, separator: &'a str) -> impl Iterator<Item = &'a str> {
    let whitespace = separator == " ";
    let split = record.split(if whitespace { "" } else { separator });
    let spaces = record.split([' ', '\t']).filter(|field| !field.is_empty());
    // Either iterator is empty at runtime. chain avoids a boxed iterator.
    spaces
        .take(if whitespace { usize::MAX } else { 0 })
        .chain(split.take(if whitespace || record.is_empty() {
            0
        } else {
            usize::MAX
        }))
}

// A single selected field need not build both split iterators, scan the
// remainder of a row, or allocate offsets. ASCII delimiters cannot split a
// UTF-8 codepoint; the caller still validates the *entire* original record.
fn single_field<'a>(record: &'a str, separator: &str, num: usize) -> &'a [u8] {
    debug_assert!(num > 0);
    let bytes = record.as_bytes();
    if separator == " " {
        // Preserve awk's space separator: collapse only spaces and tabs.
        let mut cursor = 0;
        let mut field = 1;
        loop {
            while cursor < bytes.len() && matches!(bytes[cursor], b' ' | b'\t') {
                cursor += 1;
            }
            if cursor == bytes.len() {
                return b"";
            }
            let end =
                memchr2(b' ', b'\t', &bytes[cursor..]).map_or(bytes.len(), |pos| cursor + pos);
            if field == num {
                return &bytes[cursor..end];
            }
            cursor = end;
            field += 1;
        }
    }
    if let &[delimiter] = separator.as_bytes() {
        let mut positions = memchr_iter(delimiter, bytes);
        let mut start = 0;
        for _ in 1..num {
            let Some(end) = positions.next() else {
                return b"";
            };
            start = end + 1;
        }
        let end = positions.next().unwrap_or(bytes.len());
        return &bytes[start..end];
    }
    record
        .split(separator)
        .nth(num - 1)
        .unwrap_or_default()
        .as_bytes()
}
fn write_record(
    out: &mut impl Write,
    record: &str,
    number: usize,
    separator: &str,
    projections: &[Projection],
) -> io::Result<()> {
    if let [Projection::Field(0)] = projections {
        out.write_all(record.as_bytes())?;
    } else if let [Projection::Field(field)] = projections {
        out.write_all(single_field(record, separator, *field))?;
    } else {
        let fields: Vec<_> = fields(record, separator).collect();
        for (i, part) in projections.iter().enumerate() {
            if i != 0 {
                out.write_all(b" ")?;
            }
            match *part {
                Projection::Field(0) => out.write_all(record.as_bytes())?,
                Projection::Field(field) => out.write_all(
                    fields
                        .get(field - 1)
                        .copied()
                        .unwrap_or_default()
                        .as_bytes(),
                )?,
                Projection::FieldCount => write!(out, "{}", fields.len())?,
                Projection::RecordNumber => write!(out, "{number}")?,
            }
        }
    }
    out.write_all(b"\n")
}

impl Awk {
    pub fn run(self) -> ExitCode {
        let (filter, projections) = match program(&self.program) {
            Ok(parsed) => parsed,
            Err(err) => {
                eprintln!("awk: {err}");
                return ExitCode::from(2);
            }
        };
        if self.separator.is_empty() || self.separator.contains('\n') {
            eprintln!("awk: expected nonempty literal separator without a newline");
            return ExitCode::from(2);
        }
        let stdin = io::stdin();
        let mut out = BufWriter::with_capacity(BLOCK_SIZE, io::stdout().lock());
        let mut number = 0;
        let parallel_plan = match filter {
            Some(_) => None,
            None => awk_parallel::Plan::new(&self.separator, &projections),
        };
        for path in default_stdin(self.files) {
            let parallel =
                parallel_plan.and_then(|plan| awk_parallel::try_file(&path, plan, &mut out));
            let result = parallel.unwrap_or_else(|| {
                open_records(&path, &stdin, |reader| {
                    each_text_record(reader, |text, _| {
                        number += 1;
                        if filter
                            .as_ref()
                            .is_none_or(|filter| filter.accepts(text, &self.separator))
                        {
                            write_record(&mut out, text, number, &self.separator, &projections)?;
                        }
                        Ok(true)
                    })
                })
            });
            if let Err(err) = result {
                if err.kind() == io::ErrorKind::BrokenPipe {
                    return ExitCode::SUCCESS;
                }
                eprintln!("awk: {}: {err}", path.display());
                return ExitCode::from(2);
            }
        }
        match out.flush() {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) if err.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("awk: stdout: {err}");
                ExitCode::from(2)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coalesced_matching_records_keep_gaps_crlf_and_unterminated_bytes() {
        let input = b"skip\nWARN1\nWARN2\nWARN3\r\nWARN4\nmiss\nWARN\xFF\r\nWARN5\r";
        let mut work = GrepWork {
            input: input.to_vec(),
            length: input.len(),
            output: Vec::new(),
        };
        work.scan(&memmem::Finder::new(b"WARN"));
        assert_eq!(
            work.output,
            b"WARN1\nWARN2\nWARN3\nWARN4\nWARN\xFF\nWARN5\r\n"
        );
    }

    #[test]
    fn matching_handles_chunk_boundaries_and_unterminated_last_line() {
        let bytes = b"miss\r\nchar WARN\r\nWARN WARN\nno\nends WARN";
        let finder = memmem::Finder::new("WARN");
        for capacity in 1..24 {
            let mut reader = BufReader::with_capacity(capacity, bytes.as_slice());
            let mut matches = Vec::new();
            each_literal_match(&mut reader, &finder, |record, _| {
                matches.push(record.to_vec());
                Ok(true)
            })
            .unwrap();
            assert_eq!(
                matches,
                vec![
                    b"char WARN".to_vec(),
                    b"WARN WARN".to_vec(),
                    b"ends WARN".to_vec()
                ],
                "{capacity}"
            );
            let mut reader = BufReader::with_capacity(capacity, bytes.as_slice());
            let mut records = Vec::new();
            each_record(&mut reader, |record, number| {
                records.push((record.to_vec(), number));
                Ok(true)
            })
            .unwrap();
            assert_eq!(
                records.last(),
                Some(&(b"ends WARN".to_vec(), 5)),
                "{capacity}"
            );
        }
    }

    #[test]
    fn batched_utf8_validation_preserves_prior_rows_and_split_codepoints() {
        let input = "a,é\r\nb,🌾\nc,中";
        for capacity in 1..=input.len() + 2 {
            let mut reader = BufReader::with_capacity(capacity, input.as_bytes());
            let mut records = Vec::new();
            each_text_record(&mut reader, |record, _| {
                records.push(record.to_owned());
                Ok(true)
            })
            .unwrap();
            assert_eq!(records, ["a,é", "b,🌾", "c,中"], "{capacity}");
        }
        let input = b"valid\r\nokay\ninvalid\xff\nthird";
        for capacity in 1..=input.len() + 2 {
            let mut reader = BufReader::with_capacity(capacity, input.as_slice());
            let mut records = Vec::new();
            let error = each_text_record(&mut reader, |record, _| {
                records.push(record.to_owned());
                Ok(true)
            })
            .unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
            assert_eq!(records, ["valid", "okay"], "{capacity}");
        }
    }
    #[test]
    fn fast_field_selection_matches_full_utf8_split() {
        for record in [
            "",
            "a,b,c",
            ",,last,",
            "a|b||c",
            "a\t   b ",
            "  ",
            "é,🌕,ç",
            "é💡b💡c",
            "xy",
            "a\rb",
        ] {
            for separator in [" ", ",", "|", "💡", "xy", "\r", "\t"] {
                for index in [1, 2, 3, 4, 7, usize::MAX] {
                    assert_eq!(
                        single_field(record, separator, index),
                        fields(record, separator)
                            .nth(index - 1)
                            .unwrap_or_default()
                            .as_bytes(),
                        "record={record:?}, separator={separator:?}, index={index}"
                    );
                }
            }
        }
    }
    #[test]
    fn large_file_pipeline_preserves_binary_lines_and_long_record_fallback() {
        if std::thread::available_parallelism().map_or(1, usize::from) < 3 {
            return;
        }
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = fs::remove_file(&self.0);
            }
        }
        let path =
            std::env::temp_dir().join(format!("mikasa-grep-pipeline-test-{}", std::process::id()));
        let fixture = Scratch(path);
        let line = b"miss\r\nWARN WARN\r\n\xff\0WARN\nignore\n";
        let mut bytes = line.repeat((PIPE_MIN_FILE as usize / line.len()) + 10);
        let finder = memmem::Finder::new("WARN");
        for long in [false, true] {
            if long {
                // Some earlier chunks have already been dispatched when the
                // next record fills a whole fixed worker buffer.
                bytes.extend(std::iter::repeat_n(b'x', PIPE_BLOCK * 2 + 17));
                bytes.extend_from_slice(b"WARN\n");
            }
            bytes.extend_from_slice(b"final\xffWARN\r");
            fs::write(&fixture.0, &bytes).unwrap();
            let mut expected = Vec::new();
            each_literal_match(
                &mut BufReader::with_capacity(BLOCK_SIZE, bytes.as_slice()),
                &finder,
                |line, _| {
                    expected.extend_from_slice(line);
                    expected.push(b'\n');
                    Ok(true)
                },
            )
            .unwrap();
            let mut actual = BufWriter::new(Vec::new());
            assert!(literal_regular_file(
                &mut File::open(&fixture.0).unwrap(),
                &finder,
                &mut actual
            )
            .expect("large file pipeline available")
            .unwrap());
            assert_eq!(actual.into_inner().unwrap(), expected, "long={long}");
            bytes.truncate(bytes.len() - b"final\xffWARN\r".len());
        }
    }
    #[test]
    fn simple_literal_args_match_the_canonical_parser() {
        use clap::FromArgMatches;
        use std::ffi::OsString;
        let canonical = |args: &[OsString]| {
            let argv = std::iter::once(OsString::from("grep")).chain(args.iter().cloned());
            let matches = Grep::augment_args(clap::Command::new("grep"))
                .try_get_matches_from(argv)
                .unwrap();
            Grep::from_arg_matches(&matches).unwrap()
        };
        for args in [
            vec!["WARN"],
            vec!["-F", "WARN"],
            vec!["--fixed-strings", "WARN", "file with spaces.log"],
            vec!["-F", "", "file.log"],
            vec!["a b", "-"],
            vec!["olá", "日志.txt"],
            vec!["line\nbreak", "file.log"],
        ] {
            let args: Vec<OsString> = args.into_iter().map(OsString::from).collect();
            assert_eq!(Grep::simple_args(&args).unwrap(), canonical(&args));
        }
        for args in [
            vec![],
            vec!["--help"],
            vec!["-F"],
            vec!["--", "WARN"],
            vec!["-F", "-WARN", "file"],
            vec!["WARN", "-file"],
            vec!["WARN", ""],
            vec!["WARN", "one", "two"],
            vec!["-E", "WARN"],
            vec!["-Fin", "WARN"],
            vec!["-a", "WARN"],
        ] {
            let args: Vec<OsString> = args.into_iter().map(OsString::from).collect();
            assert!(Grep::simple_args(&args).is_none(), "{args:?}");
        }
        for flags in ["-a", "--text", "-ain"] {
            let options = canonical(&[flags.into(), "WARN".into()]);
            assert!(options.text, "{flags}");
            assert_eq!(options.pattern, "WARN");
        }
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            let args = vec![
                OsString::from("WARN"),
                OsString::from_vec(b"file\xff".to_vec()),
            ];
            assert_eq!(Grep::simple_args(&args).unwrap(), canonical(&args));
            let args = vec![OsString::from_vec(b"bad\xff".to_vec())];
            assert!(Grep::simple_args(&args).is_none());
        }
    }

    #[test]
    fn sequential_literal_file_preserves_small_and_overlong_records() {
        let path =
            std::env::temp_dir().join(format!("mikasa-grep-small-test-{}", std::process::id()));
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = fs::remove_file(&self.0);
            }
        }
        let fixture = Scratch(path);
        let finder = memmem::Finder::new("WARN");
        let mut overlong = vec![b'x'; RAW_LITERAL_BLOCK + 17];
        overlong.extend_from_slice(b"WARN\r\nmiss\nlast\xffWARN\r");
        for (bytes, matched) in [
            (b"miss\r\n\xffWARN\0\r\nfinalWARN\r".to_vec(), true),
            (overlong, true),
            (b"miss\r\n\xff\0\n".to_vec(), false),
            (vec![], false),
        ] {
            fs::write(&fixture.0, &bytes).unwrap();
            let mut expected = Vec::new();
            each_literal_match(
                &mut BufReader::with_capacity(BLOCK_SIZE, bytes.as_slice()),
                &finder,
                |line, _| {
                    expected.extend_from_slice(line);
                    expected.push(b'\n');
                    Ok(true)
                },
            )
            .unwrap();
            let mut actual = BufWriter::new(Vec::new());
            assert_eq!(
                literal_regular_file(&mut File::open(&fixture.0).unwrap(), &finder, &mut actual)
                    .expect("sequential literal file available")
                    .unwrap(),
                matched
            );
            assert_eq!(actual.into_inner().unwrap(), expected);
        }
    }
    #[test]
    fn adaptive_pipeline_preserves_density_changes_and_empty_output() {
        if std::thread::available_parallelism().map_or(1, usize::from) < 4 {
            return;
        }
        let path =
            std::env::temp_dir().join(format!("mikasa-grep-adaptive-test-{}", std::process::id()));
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = fs::remove_file(&self.0);
            }
        }
        let fixture = Scratch(path);
        let finder = memmem::Finder::new("WARN");
        // First low-output chunks select the narrower pipeline. Later dense
        // chunks widen it; include binary, CRLF and a long record across slots.
        let miss = b"no match in this row\r\n";
        let dense = b"\xffWARN WARN payload\r\n";
        let mut bytes = miss.repeat(PIPE_BLOCK * 3 / miss.len());
        bytes.extend(dense.repeat(PIPE_ADAPTIVE_FILE as usize / dense.len()));
        bytes.extend(std::iter::repeat_n(b'x', PIPE_BLOCK + 73));
        bytes.extend_from_slice(b"WARN\nfinalWARN\r");
        // Force a parallel -> sequential -> parallel transition, not merely
        // growth from two to four workers in a single dense region.
        let mut alternating = dense.repeat(4 * 1024 * 1024 / dense.len());
        alternating.extend(miss.repeat(8 * 1024 * 1024 / miss.len()));
        alternating.extend(dense.repeat(8 * 1024 * 1024 / dense.len()));
        alternating.extend_from_slice(b"lastWARN\r");
        // The initial dense burst ends before the pipeline-entry sample.
        let mut short_burst = dense.repeat(500 * 1024 / dense.len());
        short_burst.extend(miss.repeat(9 * 1024 * 1024 / miss.len()));
        for (data, should_select) in [
            (short_burst, true),
            (alternating, true),
            (bytes, true),
            (
                miss.repeat(PIPE_ADAPTIVE_FILE as usize / miss.len() + 1),
                false,
            ),
        ] {
            fs::write(&fixture.0, &data).unwrap();
            let mut expected = Vec::new();
            each_literal_match(
                &mut BufReader::with_capacity(BLOCK_SIZE, data.as_slice()),
                &finder,
                |line, _| {
                    expected.extend_from_slice(line);
                    expected.push(b'\n');
                    Ok(true)
                },
            )
            .unwrap();
            let mut actual = BufWriter::new(Vec::new());
            assert_eq!(
                literal_regular_file(&mut File::open(&fixture.0).unwrap(), &finder, &mut actual)
                    .expect("adaptive file pipeline available")
                    .unwrap(),
                should_select
            );
            assert_eq!(actual.into_inner().unwrap(), expected);
        }
    }
    #[test]
    fn awk_record_fields() {
        let mut out = Vec::new();
        let projections = projection("{print NR, NF, $2, $4}").unwrap();
        write_record(&mut out, " a\t b  c ", 17, " ", &projections).unwrap();
        assert_eq!(out, b"17 3 b \n");
        let mut out = Vec::new();
        write_record(&mut out, "a,,c", 1, ",", &projection("{print $2}").unwrap()).unwrap();
        assert_eq!(out, b"\n");
        assert!(projection("BEGIN {print system(\"echo no\")}").is_err());
    }
    #[test]
    fn awk_patterns() {
        let run = |source: &str, line: &str| {
            let (filter, _) = program(source).unwrap();
            filter.unwrap().accepts(line, " ")
        };
        assert!(run("/a\\/b/", "x a/b"));
        assert!(!run("!/^#/ {print $1}", "# note"));
        assert!(run("$2 ~ /^b/", "a bee"));
        assert!(!run("$2 !~ /^b/", "a bee"));
        assert!(program("/open").is_err());
        assert!(program("/a/ {system(1)}").is_err());
    }
}
