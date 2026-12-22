//! Bounded source-only presentation of diagnostics from Astra's loan checker.
#![forbid(unsafe_code)]

use astra_vm::native_contract::{self, BorrowDiagnostic};
use mikasa_syntax::{
    ast::Span,
    capabilities,
    config::{self, ConfigTarget},
    program::Item,
};
use serde_json::{json, Value};
use std::path::Path;

const SCHEMA: &str = "mikasa.fix.explain.v1";
const SCOPE: &str = "standalone_astra_loan_check";

fn compact(text: &str, limit: usize) -> String {
    let mut chars = text.trim().chars();
    let mut out: String = chars
        .by_ref()
        .take(limit)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

fn location(source: &str, span: Span) -> Option<Value> {
    let (start, end) = (span.start as usize, span.end as usize);
    if start >= end {
        return None;
    }
    let text = source.get(start..end)?;
    let prefix = source.get(..start)?;
    let line = 1 + prefix.bytes().filter(|&b| b == b'\n').count();
    let column = 1 + prefix
        .rsplit('\n')
        .next()?
        .trim_start_matches('\u{feff}')
        .chars()
        .count();
    Some(json!({
        "line": line,
        "column": column,
        "span_bytes": [start, end],
        "snippet": compact(text, 80)
    }))
}

fn unsupported(error: &str) -> (i32, Value) {
    (
        2,
        json!({"schema":SCHEMA, "scope":SCOPE, "status":"unsupported", "reason":compact(error,180)}),
    )
}

fn check(source: &str) -> Result<Option<BorrowDiagnostic>, String> {
    crate::mikasa_inspect::check_source_limits(source)?;
    // Refuse conditional builds rather than silently choosing a target. This
    // probe only detects configuration attributes; its output isn't checked.
    let probe = config::filter_source(
        source,
        ConfigTarget::new("linux", "x86_64", "unix", "native"),
    )
    .map_err(|err| err.to_string())?;
    if matches!(probe, std::borrow::Cow::Owned(_)) {
        return Err("this diagnosis accepts standalone source without #[config]".into());
    }
    let masked = capabilities::prepare_source(source).map_err(|err| err.to_string())?;
    let program = capabilities::parse_for_check(&masked);
    if program.items.is_empty() {
        return Err("no standalone source items to check".into());
    }
    if program
        .items
        .iter()
        .any(|item| matches!(item, Item::Import { .. }))
    {
        return Err("this diagnosis accepts standalone source without imports".into());
    }
    native_contract::explain_borrow(&program)
}

fn explain(source: &str) -> (i32, Value) {
    match check(source) {
        Ok(None) => (0, json!({"schema":SCHEMA, "scope":SCOPE, "status":"clear"})),
        Ok(Some(diag)) => {
            let live_use = diag.witness.and_then(|span| location(source, span));
            let mut suggestions = Vec::new();
            if live_use.is_some() {
                suggestions.push(json!({
                    "id":"shorten_loan",
                    "text":"Move the loan's use before the conflict if behavior stays the same."
                }));
            }
            suggestions.push(json!({
                "id":"separate_owners",
                "text":"Use distinct owners if the operations need independent state."
            }));
            (
                1,
                json!({
                    "schema":SCHEMA, "scope":SCOPE, "status":"borrow_conflict",
                    "diagnostic":{
                        "code":diag.code,
                        "message":compact(&diag.message, 140),
                        "owner":compact(&diag.owner, 64),
                        "loan":compact(&diag.loan, 64),
                        "live_loan":compact(&diag.live_loan, 64),
                        "conflict":location(source, diag.conflict),
                        "origin":location(source, diag.origin),
                        "live_use":live_use
                    },
                    "suggestions":suggestions,
                    "recheck":"astra check --native FILE.mika"
                }),
            )
        }
        Err(error) => unsupported(&error),
    }
}

pub(crate) fn run(path: &Path) -> i32 {
    let report = crate::mikasa_inspect::read_source(path).map(|source| {
        // Match inspect's bounded-input approach for recursive syntax work.
        std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(move || explain(&source))
            .map_or_else(
                |err| unsupported(&err.to_string()),
                |worker| {
                    worker
                        .join()
                        .unwrap_or_else(|_| unsupported("diagnostic worker failed"))
                },
            )
    });
    let (exit, value) = report.unwrap_or_else(|err| unsupported(&err));
    println!("{value}");
    exit
}
