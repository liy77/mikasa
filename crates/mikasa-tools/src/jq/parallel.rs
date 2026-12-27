//! Ordered, bounded parallel projection of large regular JSON Lines files.
//!
//! Each worker uses the existing full serde validation/projector. No input is
//! assumed valid from its layout, no speculative later output escapes an
//! earlier parse error, and non-line-delimited input returns to the original
//! parser at the last successfully consumed value. Only simple raw projection
//! filters qualify; interactive/unbuffered streams use the sequential route.
use super::{projected::Projection, Failure, Op, Output, ResultRow};
use memchr::{memchr, memrchr};
use std::thread;

const MIN_PART_BYTES: usize = 256 * 1024;
pub(super) const MAX_BATCH_BYTES: usize = 4 * 1024 * 1024;
pub(super) const MIN_FILE_BYTES: u64 = 1024 * 1024;

pub(super) fn workers(ops: &[Op]) -> usize {
    let Some((last, predicates)) = ops.split_last() else {
        return 1;
    };
    if !matches!(last, Op::Key(_))
        || !predicates.iter().all(
            |op| matches!(op, Op::SelectEq(path, _, _) if matches!(path.as_slice(), [Op::Key(_)])),
        )
    {
        return 1;
    }
    thread::available_parallelism().map_or(1, |n| n.get().min(8))
}

enum State {
    Complete,
    // The existing sequential parser must retry from consumed.
    Fallback,
    Failure(Failure),
}

struct Chunk {
    consumed: usize,
    output: Vec<u8>,
    last_false_or_null: Option<bool>,
    state: State,
}

fn trim_end(input: &[u8]) -> Option<usize> {
    input
        .iter()
        .rposition(|b| !matches!(b, b' ' | b'\n' | b'\r' | b'\t'))
        .map(|idx| idx + 1)
}

fn parse_chunk(
    input: &[u8],
    limit: u64,
    ops: &[Op],
    project: &Projection<'_>,
    compact: bool,
) -> Chunk {
    let mut chunk = Chunk {
        consumed: 0,
        output: Vec::with_capacity(input.len().min(256 * 1024)),
        last_false_or_null: None,
        state: State::Complete,
    };
    let mut end = 0;
    while end < input.len() {
        let begin = end;
        end = memchr(b'\n', &input[begin..]).map_or(input.len(), |p| begin + p + 1);
        let Some(last) = trim_end(&input[begin..end]) else {
            continue;
        };
        let next = begin + last;
        let row = match project.parse(&input[chunk.consumed..next]) {
            Ok(row) => row,
            Err(_) => {
                chunk.state = State::Fallback;
                break;
            }
        };
        if (next - chunk.consumed) as u64 > limit {
            chunk.state = State::Failure(Failure::Input(
                "input value exceeds --max-value-bytes".into(),
            ));
            break;
        }
        // A simple projection emits at most one value per row. Composite
        // outputs may grow considerably under pretty-printing, so leave them
        // on the original sequential path. No bytes from a fallback row have
        // been added to the worker's output.
        let mut fallback = false;
        let output = &mut chunk.output;
        let last_status = &mut chunk.last_false_or_null;
        let result = project.select(&row, ops, &mut |value| {
            if matches!(
                value,
                Output::Value(serde_json::Value::Object(_) | serde_json::Value::Array(_))
            ) {
                fallback = true;
                return Ok(());
            }
            if let Some(text) = value.as_str() {
                output.extend_from_slice(text.as_bytes());
            } else {
                value
                    .write(output, compact)
                    .map_err(|e| Failure::Io(e.into()))?;
            }
            output.push(b'\n');
            *last_status = Some(value.false_or_null());
            Ok(())
        });
        if fallback {
            chunk.state = State::Fallback;
            break;
        }
        if let Err(error) = result {
            chunk.state = State::Failure(error);
            break;
        }
        chunk.consumed = next;
    }
    chunk
}

#[derive(Clone, Copy)]
pub(super) struct Settings {
    pub limit: u64,
    pub workers: usize,
    pub compact: bool,
}

/// Return None when there are not enough complete lines or workers, otherwise
/// return the consumed prefix and whether the sequential parser must resume.
/// The caller retains *all* whitespace after the last consumed value.
pub(super) fn process(
    input: &[u8],
    eof: bool,
    settings: Settings,
    ops: &[Op],
    project: &Projection<'_>,
    sink: &mut impl FnMut(Output<'_>) -> ResultRow,
) -> Result<Option<(usize, bool)>, Failure> {
    let Settings {
        limit,
        workers,
        compact,
    } = settings;
    let available = if eof {
        input.len()
    } else {
        memrchr(b'\n', input).map_or(0, |n| n + 1)
    };
    let workers = workers.min(available / MIN_PART_BYTES);
    if workers < 2 {
        return Ok(None);
    }
    // Partition at the last non-whitespace byte before a newline, rather than
    // at the next line start: the original budget counts leading whitespace
    // from the preceding value's end, even across partition boundaries.
    let mut points = Vec::with_capacity(workers + 1);
    points.push(0);
    for i in 1..workers {
        let target = available * i / workers;
        let Some(newline) = memchr(b'\n', &input[target..available]).map(|n| target + n) else {
            continue;
        };
        if let Some(split) = trim_end(&input[..=newline]) {
            if split > *points.last().unwrap_or(&0) && split < available {
                points.push(split);
            }
        }
    }
    points.push(available);
    if points.len() < 3 {
        return Ok(None);
    }

    // Spawn bounded workers only for these large partitions. A failed thread
    // creation or unexpected worker failure produces no output; ordinary
    // projection can safely retry. Ordered collection prevents later rows
    // from overtaking an earlier error, even when their parse finishes first.
    let chunks = thread::scope(|scope| {
        let mut handles = Vec::with_capacity(points.len() - 1);
        for range in points.windows(2) {
            let part = &input[range[0]..range[1]];
            let handle = thread::Builder::new()
                .spawn_scoped(scope, move || {
                    parse_chunk(part, limit, ops, project, compact)
                })
                .ok()?;
            handles.push(handle);
        }
        handles
            .into_iter()
            .map(|handle| handle.join().ok())
            .collect::<Option<Vec<_>>>()
    });
    let Some(chunks) = chunks else {
        return Ok(None);
    };
    let mut consumed = 0;
    for (range, chunk) in points.windows(2).zip(chunks) {
        if let Some(last) = chunk.last_false_or_null {
            sink(Output::Batch(&chunk.output, last))?;
        }
        consumed = range[0] + chunk.consumed;
        match chunk.state {
            State::Fallback => return Ok(Some((consumed, true))),
            State::Failure(error) => return Err(error),
            State::Complete => {
                // A complete non-final partition must consume its boundary.
                // In the final partition trailing whitespace is retained.
                if range[1] != available && consumed != range[1] {
                    return Ok(Some((consumed, true)));
                }
            }
        }
    }
    Ok(Some((consumed, false)))
}

#[cfg(test)]
mod tests {
    use super::super::{filter, stream};
    use super::*;

    fn prefix(n: usize) -> Vec<u8> {
        let mut data = Vec::new();
        for i in 0..n {
            use std::io::Write;
            writeln!(
                data,
                "{{\"k\":\"row-{i:07}\",\"flag\":{},\"ignored\":{{\"text\":\"a\\\\b\",\"values\":[1,-2,null]}}}}",
                i % 3 == 0
            ).unwrap();
        }
        data
    }

    fn record(value: Output<'_>, output: &mut Vec<u8>, last: &mut Option<bool>) -> ResultRow {
        if let Output::Batch(bytes, status) = value {
            output.extend_from_slice(bytes);
            *last = Some(status);
            return Ok(());
        }
        if let Some(text) = value.as_str() {
            output.extend_from_slice(text.as_bytes());
        } else {
            value
                .write(output, false)
                .map_err(|e| Failure::Io(e.into()))?;
        }
        output.push(b'\n');
        *last = Some(value.false_or_null());
        Ok(())
    }

    fn kind(result: ResultRow) -> u8 {
        match result {
            Ok(()) => 0,
            Err(Failure::Input(_)) => 4,
            Err(Failure::Filter(_)) => 5,
            Err(Failure::Io(_) | Failure::Program(_)) => 2,
        }
    }

    fn compare(input: &[u8], query: &str, limit: u64) -> (usize, u8, Option<bool>) {
        let ops = filter(query).unwrap();
        let project = Projection::for_ops(&ops).unwrap();
        let mut expected = Vec::new();
        let mut expected_status = None;
        let expected_code = kind(stream(input, limit, &ops, &mut |v| {
            record(v, &mut expected, &mut expected_status)
        }));
        let mut actual = Vec::new();
        let mut actual_status = None;
        let mut sink = |v: Output<'_>| record(v, &mut actual, &mut actual_status);
        let processed = process(
            input,
            true,
            Settings {
                limit,
                workers: 4,
                compact: false,
            },
            &ops,
            &project,
            &mut sink,
        );
        let actual_code = match processed {
            Ok(Some((consumed, _))) => kind(stream(&input[consumed..], limit, &ops, &mut sink)),
            Ok(None) => panic!("fixture did not create parallel partitions"),
            Err(error) => kind(Err(error)),
        };
        assert_eq!(actual_code, expected_code);
        assert_eq!(actual_status, expected_status);
        assert_eq!(actual.len(), expected.len());
        assert!(
            actual == expected,
            "parallel reordered, omitted or duplicated output"
        );
        (actual.len(), actual_code, actual_status)
    }

    #[test]
    fn ordered_workers_validate_and_preserve_duplicate_unicode_values() {
        let mut data = prefix(12000);
        data.extend_from_slice(b"{\"k\":\"old\",\"\\u006b\":\"\\uD83D\\uDE00\",\"flag\":true}\n\n");
        data.extend_from_slice(b"{\"k\":false,\"flag\":true}\n{\"k\":\"filtered\",\"flag\":false}");
        let (_, code, last) = compare(&data, "select(.flag == true) | .k", 2_000_000);
        assert_eq!(code, 0);
        assert_eq!(last, Some(true));
        assert_eq!(compare(&data, ".k", 2_000_000).1, 0);
    }

    #[test]
    fn earlier_malformed_or_invalid_ignored_fields_stop_later_partitions() {
        for bad in [
            b"{\"k\":\"not emitted\",\"flag\":false,\"ignored\":\"\\uD800\"}\n".as_slice(),
            b"{\"k\":\"not emitted\",\"flag\":false,\"ignored\":\"\xff\"}\n".as_slice(),
            b"{\"k\":\"not emitted\",\"flag\":false,\"ignored\":1e9999}\n".as_slice(),
            b"{\"k\":\"not emitted\",\"flag\":false,\"ignored\":[1,]}\n".as_slice(),
        ] {
            let mut data = prefix(6000);
            data.extend_from_slice(bad);
            data.extend(prefix(6000));
            let (len, code, _) = compare(&data, "select(.flag == true) | .k", 2_000_000);
            assert_eq!(code, 4);
            assert!(len > 0);
        }
    }

    #[test]
    fn fallback_handles_pretty_json_and_composite_output_without_replay() {
        let mut data = prefix(6000);
        data.extend_from_slice(b"{\n\"k\":\"pretty\",\n\"flag\":true\n}\n");
        data.extend_from_slice(b"{\"k\":{\"z\":1,\"a\":2},\"flag\":true}\n");
        data.extend(prefix(6000));
        assert_eq!(compare(&data, ".k", 2_000_000).1, 0);
        let mut composite = prefix(6000);
        composite.extend_from_slice(b"{\"k\":[\"hello\",2],\"flag\":true}\n");
        composite.extend(prefix(6000));
        assert_eq!(compare(&composite, ".k", 2_000_000).1, 0);
    }

    #[test]
    fn partition_whitespace_counts_towards_next_value_budget() {
        let mut data = prefix(6000);
        data.extend(std::iter::repeat_n(b'\n', 600_001));
        data.extend_from_slice(b"{\"k\":\"too late\"}\n");
        data.extend(prefix(6000));
        assert_eq!(compare(&data, ".k", 600_000).1, 4);
    }

    #[test]
    fn incomplete_batch_does_not_emit_final_partial_line() {
        let mut data = prefix(12000);
        let valid_end = data.len();
        data.extend_from_slice(b"{\"k\":\"partial");
        let ops = filter(".k").unwrap();
        let project = Projection::for_ops(&ops).unwrap();
        let mut output = Vec::new();
        let mut last = None;
        let result = process(
            &data,
            false,
            Settings {
                limit: 2_000_000,
                workers: 4,
                compact: false,
            },
            &ops,
            &project,
            &mut |v| record(v, &mut output, &mut last),
        );
        let Ok(Some((consumed, false))) = result else {
            panic!("complete prefix expected")
        };
        // The byte after the last value is its newline. Keep it for the next
        // value budget along with the incomplete object.
        assert_eq!(consumed, valid_end - 1);
        assert!(!String::from_utf8(output).unwrap().contains("partial"));
    }
}
