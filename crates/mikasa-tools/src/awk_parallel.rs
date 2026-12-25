//! Bounded ordered AWK projection for large regular files. ASCII separators
//! preserve the original text semantics; every byte is still validated as
//! UTF-8. Small files, stdin, non-regular streams and general projections
//! retain the original streaming implementation.
use super::{each_text_record, utf8_error, Projection, BLOCK_SIZE};
use memchr::{memchr, memchr2, memchr_iter, memrchr};
use std::{
    collections::VecDeque,
    fs::{self, File},
    io::{self, BufRead, BufReader, BufWriter, Read, Write},
    path::Path,
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
};

const BATCH: usize = 512 * 1024;
const MIN_FILE_BYTES: u64 = 4 * 1024 * 1024;
const WORKER_CAP: usize = 4;

#[derive(Clone, Copy)]
pub(super) enum Plan {
    Whole,
    Spaces(usize),
    Byte(u8, usize),
}
impl Plan {
    pub(super) fn new(separator: &str, projections: &[Projection]) -> Option<Self> {
        match projections {
            [Projection::Field(0)] => Some(Self::Whole),
            [Projection::Field(num)] if separator == " " => Some(Self::Spaces(*num)),
            [Projection::Field(num)] => match separator.as_bytes() {
                &[byte] => Some(Self::Byte(byte, *num)),
                _ => None,
            },
            _ => None,
        }
    }

    #[inline]
    fn select(self, bytes: &[u8]) -> &[u8] {
        match self {
            Self::Whole => bytes,
            Self::Spaces(num) => {
                let mut cursor = 0;
                let mut field = 1;
                loop {
                    while cursor < bytes.len() && matches!(bytes[cursor], b' ' | b'\t') {
                        cursor += 1;
                    }
                    if cursor == bytes.len() {
                        return b"";
                    }
                    let end = memchr2(b' ', b'\t', &bytes[cursor..])
                        .map_or(bytes.len(), |pos| cursor + pos);
                    if field == num {
                        return &bytes[cursor..end];
                    }
                    cursor = end;
                    field += 1;
                }
            }
            Self::Byte(delimiter, num) => {
                let mut positions = memchr_iter(delimiter, bytes);
                let mut start = 0;
                for _ in 1..num {
                    let Some(end) = positions.next() else {
                        return b"";
                    };
                    start = end + 1;
                }
                let end = positions.next().unwrap_or(bytes.len());
                &bytes[start..end]
            }
        }
    }
}

// Each work slot is reused for the lifetime of the pipeline. Inputs and
// outputs stay bounded by one fixed-size block (plus one terminal newline).
struct Work {
    input: Vec<u8>,
    length: usize,
    output: Vec<u8>,
    error: Option<io::Error>,
}
impl Work {
    fn new(batch: usize) -> Option<Self> {
        let mut input = Vec::new();
        let mut output = Vec::new();
        input.try_reserve_exact(batch).ok()?;
        output.try_reserve_exact(batch + 1).ok()?;
        input.resize(batch, 0);
        Some(Self {
            input,
            length: 0,
            output,
            error: None,
        })
    }
    fn scan(&mut self, plan: Plan) {
        self.output.clear();
        self.error = project(&self.input[..self.length], plan, &mut self.output);
    }
}

// Each block begins at a record boundary and ends at a newline or actual EOF.
// A block-wide UTF-8 check removes per-record validation overhead on valid
// input. If invalid, check rows in order to preserve the exact first error
// and allow output from earlier valid records.
fn project(bytes: &[u8], plan: Plan, output: &mut Vec<u8>) -> Option<io::Error> {
    let valid = std::str::from_utf8(bytes).is_ok();
    if valid && matches!(plan, Plan::Whole) && memchr(b'\r', bytes).is_none() {
        output.extend_from_slice(bytes);
        if !bytes.is_empty() && !bytes.ends_with(b"\n") {
            output.push(b'\n');
        }
        return None;
    }
    let mut start = 0;
    for end in memchr_iter(b'\n', bytes) {
        let record = &bytes[start..end];
        let record = record.strip_suffix(b"\r").unwrap_or(record);
        if !valid {
            if let Err(error) = std::str::from_utf8(record) {
                return Some(utf8_error(error));
            }
        }
        output.extend_from_slice(plan.select(record));
        output.push(b'\n');
        start = end + 1;
    }
    // An unterminated last record retains its final CR.
    if start < bytes.len() {
        let record = &bytes[start..];
        if !valid {
            if let Err(error) = std::str::from_utf8(record) {
                return Some(utf8_error(error));
            }
        }
        output.extend_from_slice(plan.select(record));
        output.push(b'\n');
    }
    None
}

fn sequential(input: &mut dyn BufRead, plan: Plan, out: &mut impl Write) -> io::Result<()> {
    each_text_record(input, |record, _| {
        out.write_all(plan.select(record.as_bytes()))?;
        out.write_all(b"\n")?;
        Ok(true)
    })
}

enum Next {
    Ready(Work, bool),
    End,
    LongRecord(Vec<u8>),
}

fn read_chunk(input: &mut impl Read, pending: &mut Vec<u8>, mut work: Work) -> io::Result<Next> {
    let mut count = pending.len();
    work.input[..count].copy_from_slice(pending);
    pending.clear();
    while count < work.input.len() {
        let read = match input.read(&mut work.input[count..]) {
            Ok(n) => n,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        if read == 0 {
            if count == 0 {
                return Ok(Next::End);
            }
            work.length = count;
            return Ok(Next::Ready(work, true));
        }
        count += read;
        if let Some(last) = memrchr(b'\n', &work.input[..count]) {
            work.length = last + 1;
            pending.extend_from_slice(&work.input[work.length..count]);
            return Ok(Next::Ready(work, false));
        }
    }
    // Do not grow fixed slots for a long record. After draining earlier
    // ordered results, continue the original parser from this precise prefix.
    work.input.truncate(count);
    Ok(Next::LongRecord(work.input))
}

enum Stop {
    End,
    LongRecord(Vec<u8>),
    Error(io::Error),
}
type Channel = (SyncSender<Work>, Receiver<Work>);

fn queue(
    input: &mut impl Read,
    pending: &mut Vec<u8>,
    work: Work,
    channels: &[Channel],
    active: &mut VecDeque<usize>,
    worker: usize,
) -> Option<Stop> {
    match read_chunk(input, pending, work) {
        Ok(Next::Ready(work, eof)) => {
            if channels[worker].0.send(work).is_err() {
                return Some(Stop::Error(io::Error::other("awk worker stopped")));
            }
            active.push_back(worker);
            eof.then_some(Stop::End)
        }
        Ok(Next::End) => Some(Stop::End),
        Ok(Next::LongRecord(prefix)) => Some(Stop::LongRecord(prefix)),
        Err(error) => Some(Stop::Error(error)),
    }
}

// Allocate slots and start workers before reading, so resource failure can
// fall back without losing any bytes. The single sequential reader feeds
// complete records; persistent workers overlap I/O and projection. Output
// is always drained in input order, including earlier valid records before
// a UTF-8 or I/O error. At most one fixed slot per worker is in flight.
fn pipelined(
    input: &mut impl Read,
    plan: Plan,
    workers: usize,
    batch: usize,
    out: &mut impl Write,
) -> Option<io::Result<()>> {
    let buffers = (0..workers)
        .map(|_| Work::new(batch))
        .collect::<Option<Vec<_>>>()?;
    let mut pending = Vec::new();
    pending.try_reserve_exact(batch).ok()?;
    thread::scope(|scope| {
        let mut channels = Vec::with_capacity(workers);
        for _ in 0..workers {
            let (send, receive) = mpsc::sync_channel::<Work>(1);
            let (done, result) = mpsc::sync_channel(1);
            thread::Builder::new()
                .spawn_scoped(scope, move || {
                    while let Ok(mut work) = receive.recv() {
                        work.scan(plan);
                        if done.send(work).is_err() {
                            break;
                        }
                    }
                })
                .ok()?;
            channels.push((send, result));
        }
        Some((|| -> io::Result<()> {
            let mut active = VecDeque::with_capacity(workers);
            let mut stop = None;
            for (index, work) in buffers.into_iter().enumerate() {
                stop = queue(input, &mut pending, work, &channels, &mut active, index);
                if stop.is_some() {
                    break;
                }
            }
            while let Some(index) = active.pop_front() {
                let mut work = channels[index]
                    .1
                    .recv()
                    .map_err(|_| io::Error::other("awk worker stopped"))?;
                out.write_all(&work.output)?;
                if let Some(error) = work.error.take() {
                    return Err(error);
                }
                if stop.is_none() {
                    stop = queue(input, &mut pending, work, &channels, &mut active, index);
                }
            }
            match stop {
                Some(Stop::Error(error)) => Err(error),
                Some(Stop::LongRecord(prefix)) => {
                    let source = std::io::Cursor::new(prefix).chain(input);
                    let mut buffered = BufWriter::with_capacity(BLOCK_SIZE, out);
                    sequential(
                        &mut BufReader::with_capacity(BLOCK_SIZE, source),
                        plan,
                        &mut buffered,
                    )?;
                    buffered.flush()
                }
                _ => Ok(()),
            }
        })())
    })
}

#[cfg(test)]
fn write_file(
    mut input: impl Read,
    plan: Plan,
    workers: usize,
    batch: usize,
    out: &mut impl Write,
) -> io::Result<()> {
    pipelined(&mut input, plan, workers, batch, out)
        .unwrap_or_else(|| sequential(&mut BufReader::with_capacity(BLOCK_SIZE, input), plan, out))
}

/// None means keep the original route. Metadata is used only to choose the
/// fast path. Recheck after opening in case the path changed before reading.
pub(super) fn try_file(
    path: &Path,
    plan: Plan,
    out: &mut BufWriter<impl Write>,
) -> Option<io::Result<()>> {
    if path == Path::new("-") {
        return None;
    }
    let workers = thread::available_parallelism()
        .ok()?
        .get()
        .saturating_sub(1)
        .min(WORKER_CAP);
    let metadata = fs::metadata(path).ok()?;
    if workers < 2 || !metadata.is_file() || metadata.len() < MIN_FILE_BYTES {
        return None;
    }
    Some(File::open(path).and_then(|mut file| {
        if !file
            .metadata()
            .is_ok_and(|metadata| metadata.is_file() && metadata.len() >= MIN_FILE_BYTES)
        {
            return sequential(&mut BufReader::with_capacity(BLOCK_SIZE, file), plan, out);
        }
        out.flush()?;
        // Large projected chunks are already buffered by their workers.
        let result = pipelined(&mut file, plan, workers, BATCH, out.get_mut());
        result.unwrap_or_else(|| {
            sequential(&mut BufReader::with_capacity(BLOCK_SIZE, file), plan, out)
        })
    }))
}
#[cfg(test)]
mod tests {
    use super::super::write_record;
    use super::*;

    fn compare(input: &[u8], sep: &str, field: usize, workers: usize, batch: Option<usize>) {
        let projections = [Projection::Field(field)];
        let plan = Plan::new(sep, &projections).unwrap();
        let mut expected = Vec::new();
        let mut actual = Vec::new();
        let mut reader = BufReader::with_capacity(77, input);
        let ordinary = each_text_record(&mut reader, |record, number| {
            write_record(&mut expected, record, number, sep, &projections)?;
            Ok(true)
        });
        let accelerated = match batch {
            Some(batch) => write_file(input, plan, workers, batch, &mut actual),
            None => match project(input, plan, &mut actual) {
                Some(error) => Err(error),
                None => Ok(()),
            },
        };
        assert_eq!(
            expected.len(),
            actual.len(),
            "field={field} sep={sep:?} batch={batch:?}"
        );
        assert!(
            expected == actual,
            "field={field} sep={sep:?} batch={batch:?}"
        );
        assert_eq!(
            ordinary.err().map(|e| (e.kind(), e.to_string())),
            accelerated.err().map(|e| (e.kind(), e.to_string())),
            "first error: field={field} sep={sep:?} batch={batch:?}"
        );
    }

    #[test]
    fn tiny_read_boundaries_empty_unicode_crlf_and_final_cr_match_original() {
        for input in [
            "".as_bytes(),
            "\n\n\r\n".as_bytes(),
            "a,,b,\r\nb,東京,,x\n,,🌲\r".as_bytes(),
            "  x\t y  \r\nz   \n\t\n".as_bytes(),
            "one\t two\tthree\n".as_bytes(),
            b"ok,valid\r\nokay,one\ninvalid,\xff,unselected\nlater",
            b"\xff\nnext",
            b"a,ok,z\ninvalid,\xe2\x82",
        ] {
            for cap in [1, 2, 5, 11, input.len() + 2] {
                for sep in [" ", ",", "|", "\t", "\r"] {
                    for field in [0, 1, 2, 3, 7, usize::MAX] {
                        compare(input, sep, field, 4, Some(cap));
                    }
                }
            }
        }
    }

    fn records(n: usize) -> Vec<u8> {
        let mut output = Vec::new();
        for i in 0..n {
            writeln!(output, "row-{i:07}, {},東京,,last\r", i % 1000).unwrap();
        }
        output
    }

    #[test]
    fn large_worker_partitions_preserve_order_and_first_invalid_row() {
        let mut input = records(50000);
        input.extend_from_slice(b"bad,selected,\xff,ignored\n");
        input.extend(records(50000));
        for field in [0, 1, 2, 3, 4, 7] {
            compare(&input, ",", field, 4, None);
            compare(&input, ",", field, 4, Some(600 * 1024));
        }
    }

    #[test]
    fn long_cross_batch_record_reverts_to_streaming_without_replay() {
        let mut input = b"first,ok\nlong,".to_vec();
        input.extend(std::iter::repeat_n(b'x', 3 * BLOCK_SIZE));
        input.extend_from_slice(b",end\r\nlast,unterminated\r");
        for field in [0, 1, 2, 3] {
            for cap in [17, BLOCK_SIZE, BLOCK_SIZE + 1] {
                compare(&input, ",", field, 4, Some(cap));
            }
        }
    }

    #[test]
    fn multiple_utf8_separator_stays_on_original_path() {
        assert!(Plan::new("東京", &[Projection::Field(2)]).is_none());
        assert!(Plan::new(",", &[Projection::RecordNumber]).is_none());
        assert!(Plan::new(",", &[Projection::Field(2), Projection::FieldCount]).is_none());
    }

    #[test]
    fn read_error_does_not_emit_pending_unterminated_record() {
        struct Failure;
        impl Read for Failure {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::other("fixture read failure"))
            }
        }
        let bytes = b"first,ok\nnext,partial";
        let plan = Plan::new(",", &[Projection::Field(2)]).unwrap();
        let mut actual = Vec::new();
        let actual_error =
            write_file(bytes.as_slice().chain(Failure), plan, 4, 7, &mut actual).unwrap_err();
        let mut expected = Vec::new();
        let mut reader = BufReader::with_capacity(7, bytes.as_slice().chain(Failure));
        let expected_error = sequential(&mut reader, plan, &mut expected).unwrap_err();
        assert_eq!(actual, expected);
        assert_eq!(actual, b"ok\n");
        assert_eq!(actual_error.kind(), expected_error.kind());
        assert_eq!(actual_error.to_string(), expected_error.to_string());
    }
}
