//! tower-lsp `Backend` for the Mikasa language server.
//!
//! Phase 2 surface (this commit):
//! * `initialize` / `initialized` / `shutdown`
//! * `textDocument/didOpen` / `didChange` / `didClose`
//! * `textDocument/publishDiagnostics` (syntax errors from
//!   `mikasa-syntax`)
//! * `textDocument/documentSymbol` (functions, structs, classes, impls,
//!   imports — flat list)
//! * `textDocument/hover` (built-in keyword + type cheatsheet)
//! * `textDocument/completion` (keywords + `cstd::*` with full signatures
//!   + symbols from the current file)
//! * `textDocument/signatureHelp` (parameter hints inside `(...)` after a
//!   call to a known function — cstd or user-defined in the file)

use mikasa_syntax::ast::{AstNode, ClassMember, Param, Span};
use mikasa_syntax::capabilities::strip_declarations;
use mikasa_syntax::config::{
    filter_source, system_export_targets, system_method_predicate, system_method_targets,
    system_method_unsupported, ConfigTarget,
};
use mikasa_syntax::tokenizer::tokenizer::Tokenizer;
use mikasa_syntax::{builtin_catalog, builtin_imports};
use once_cell::sync::Lazy;
use std::borrow::Cow;
use std::{path::Path, sync::Arc};
use tokio::sync::{Mutex as AsyncMutex, Semaphore};
use tower_lsp::jsonrpc::Result;
use tower_lsp::lsp_types::*;
use tower_lsp::{Client, LanguageServer};

use crate::docs::{position_to_char, Document, DocumentMap};
use crate::imports;
use crate::library_info;
use crate::locals;
use crate::rust_prelude;
use crate::stdlib_methods;

mod infer;

pub struct Backend {
    client: Client,
    docs: DocumentMap,
    analysis_slots: Arc<Semaphore>,
    document_events: Arc<AsyncMutex<()>>,
    target: std::sync::RwLock<ConfigTarget<'static>>,
    refresh: Arc<std::sync::atomic::AtomicU64>,
    watch_files: std::sync::atomic::AtomicBool,
}

impl Backend {
    pub fn new(client: Client) -> Self {
        Self {
            client,
            docs: DocumentMap::default(),
            analysis_slots: Arc::new(Semaphore::new(
                std::thread::available_parallelism()
                    .map_or(1, usize::from)
                    .clamp(1, 4),
            )),
            document_events: Arc::new(AsyncMutex::new(())),
            target: std::sync::RwLock::new(ConfigTarget::host("rust")),
            refresh: Arc::default(),
            watch_files: Default::default(),
        }
    }

    fn scheduler(&self) -> Scheduler {
        Scheduler {
            client: self.client.clone(),
            docs: self.docs.clone(),
            analysis_slots: self.analysis_slots.clone(),
            document_events: self.document_events.clone(),
            target: *self.target.read().unwrap(),
        }
    }

    fn schedule_diagnostics(&self, uri: Url, doc: &Arc<Document>, editing: bool) {
        self.scheduler().schedule(uri, doc, editing);
    }

    /// Re-analyze the other open documents once edits settle, since their
    /// imports may point at the document that just changed.
    fn refresh_dependents(&self, changed: Option<Url>) {
        use std::sync::atomic::Ordering;
        let ticket = self.refresh.fetch_add(1, Ordering::SeqCst) + 1;
        let refresh = self.refresh.clone();
        let scheduler = self.scheduler();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
            if refresh.load(Ordering::SeqCst) != ticket {
                return;
            }
            let _serial = scheduler.document_events.lock().await;
            for (uri, doc) in scheduler.docs.all() {
                if Some(&uri) == changed.as_ref() {
                    continue;
                }
                if doc.imports().iter().any(|imp| !imp.module.starts_with('@')) {
                    scheduler.schedule(uri, &doc, false);
                }
            }
        });
    }
}

struct Scheduler {
    client: Client,
    docs: DocumentMap,
    analysis_slots: Arc<Semaphore>,
    document_events: Arc<AsyncMutex<()>>,
    target: ConfigTarget<'static>,
}

impl Scheduler {
    fn schedule(&self, uri: Url, doc: &Arc<Document>, editing: bool) {
        let mut running = doc.diagnostic_worker.lock().unwrap();
        if *running {
            doc.diagnostic_again
                .store(true, std::sync::atomic::Ordering::SeqCst);
            return;
        }
        *running = true;
        drop(running);
        let worker = doc.diagnostic_worker.clone();
        let again = doc.diagnostic_again.clone();
        let docs = self.docs.clone();
        let client = self.client.clone();
        let slots = self.analysis_slots.clone();
        let document_events = self.document_events.clone();
        let target = self.target;
        tokio::spawn(async move {
            // Let already-ready edits update the Rope before starting. No
            // timer is added to a single edit: superseded work is discarded
            // while analysis runs off the JSON-RPC executor.
            if editing {
                tokio::task::yield_now().await;
            }
            let dir = imports::dir_of_uri(&uri);
            let importer = uri.to_file_path().ok();
            loop {
                let Ok(permit) = slots.acquire().await else {
                    break;
                };
                let Some(snapshot) = docs
                    .get(&uri)
                    .filter(|d| Arc::ptr_eq(&d.diagnostic_worker, &worker))
                else {
                    break;
                };
                again.store(false, std::sync::atomic::Ordering::SeqCst);
                let work = snapshot.clone();
                let dir = dir.clone();
                let importer = importer.clone();
                let result = tokio::task::spawn_blocking(move || {
                    source_diagnostics_with_importer(
                        &work,
                        dir.as_deref(),
                        importer.as_deref(),
                        target,
                    )
                })
                .await;
                drop(permit);
                if let Ok(diagnostics) = result {
                    // Mutations and the check+publish step share a gate.
                    // The source analysis above never holds this gate.
                    let _serial = document_events.lock().await;
                    if docs.current(&uri, &snapshot) {
                        client
                            .publish_diagnostics(uri.clone(), diagnostics, Some(snapshot.version))
                            .await;
                    }
                }
                // Update and release are serialized with scheduling: a change
                // racing this handoff either keeps us running or starts anew.
                let mut running = worker.lock().unwrap();
                if again.load(std::sync::atomic::Ordering::SeqCst) && docs.current(&uri, &snapshot)
                {
                    continue;
                }
                if docs.current(&uri, &snapshot)
                    || !docs
                        .get(&uri)
                        .is_some_and(|d| Arc::ptr_eq(&d.diagnostic_worker, &worker))
                {
                    *running = false;
                    return;
                }
                drop(running);
            }
            *worker.lock().unwrap() = false;
        });
    }
}

#[cfg(test)]
fn source_diagnostics(doc: &Document, dir: Option<&Path>) -> Vec<Diagnostic> {
    source_diagnostics_for_target(doc, dir, ConfigTarget::host("rust"))
}

#[cfg(test)]
fn source_diagnostics_for_target(
    doc: &Document,
    dir: Option<&Path>,
    target: ConfigTarget<'_>,
) -> Vec<Diagnostic> {
    source_diagnostics_with_importer(doc, dir, None, target)
}

fn source_diagnostics_with_importer(
    doc: &Document,
    dir: Option<&Path>,
    importer: Option<&Path>,
    target: ConfigTarget<'_>,
) -> Vec<Diagnostic> {
    if let Some(code) = crate::mui::without_markup(doc.source()) {
        let mut masked = Document::new(code, doc.version);
        masked.path.clone_from(&doc.path);
        let diagnostics = code_diagnostics(&masked, dir, importer, target);
        if let Some(found) = masked.deprecations.into_inner() {
            let _ = doc.deprecations.set(found);
        }
        return diagnostics;
    }
    code_diagnostics(doc, dir, importer, target)
}

fn code_diagnostics(
    doc: &Document,
    dir: Option<&Path>,
    importer: Option<&Path>,
    target: ConfigTarget<'_>,
) -> Vec<Diagnostic> {
    let selected = match filter_source(doc.source(), target) {
        Ok(selected) => selected,
        Err(error) => {
            return vec![Diagnostic {
                range: doc.span_to_range(error.span),
                severity: Some(DiagnosticSeverity::ERROR),
                source: Some("mikasa".to_string()),
                message: error.message,
                ..Default::default()
            }];
        }
    };
    let without_needs = match strip_declarations(&selected) {
        Ok((source, _)) => source,
        Err(error) => {
            return vec![Diagnostic {
                range: doc.span_to_range(error.span),
                severity: Some(DiagnosticSeverity::ERROR),
                source: Some("mikasa".to_string()),
                message: error.message,
                ..Default::default()
            }];
        }
    };
    let has_identity_source =
        matches!(&selected, Cow::Borrowed(_)) && matches!(&without_needs, Cow::Borrowed(_));
    let tokens = Tokenizer::new(without_needs.to_string()).into_tokens();
    let selected_parse;
    let ast = if has_identity_source {
        doc.parsed_from(&tokens)
    } else {
        selected_parse = mikasa_syntax::ast::parse_tokenized(&without_needs, tokens.clone());
        &selected_parse
    };
    let mut diagnostics: Vec<Diagnostic> = ast
        .errors
        .iter()
        .map(|e| Diagnostic {
            range: doc.span_to_range(e.span),
            severity: Some(DiagnosticSeverity::ERROR),
            source: Some("mikasa".to_string()),
            message: e.message.clone(),
            ..Default::default()
        })
        .collect();

    // Lightweight unused / undefined locals (analyze.rs).
    let macro_expansion = mikasa_syntax::macros::expand_source(&without_needs).ok();
    let macro_selected = macro_expansion
        .as_ref()
        .and_then(|expanded| filter_source(&expanded.source, target).ok());
    let comptime_expansion = macro_selected
        .as_ref()
        .and_then(|selected| mikasa_syntax::comptime::lower_source_mapped(selected).ok());
    let owned_prog;
    let prog = if has_identity_source && target == ConfigTarget::host("rust") {
        doc.program()
    } else {
        owned_prog = mikasa_syntax::program::parse_editor(&without_needs, target);
        &owned_prog
    };
    let member_error = mikasa_syntax::visibility::MEMBER_VISIBILITY_ERROR;
    let member_span = mikasa_syntax::visibility::unsupported_member_visibility(&without_needs);
    if let Some(span) = member_span {
        diagnostics.push(Diagnostic {
            range: doc.span_to_range(span),
            severity: Some(DiagnosticSeverity::ERROR),
            source: Some("mikasa".into()),
            message: member_error.into(),
            ..Default::default()
        });
    }
    let misspelled = mikasa_syntax::spelling::check(&without_needs);
    diagnostics.extend(misspelled.iter().map(|one| Diagnostic {
        range: doc.span_to_range(one.span),
        severity: Some(DiagnosticSeverity::ERROR),
        source: Some("mikasa".into()),
        message: one.message.clone(),
        ..Default::default()
    }));
    if without_needs.contains("macro")
        || without_needs.contains("comptime")
        || prog.items.iter().any(|item| {
            matches!(
                item,
                mikasa_syntax::program::Item::Import {
                    kind: mikasa_syntax::program::ImportKind::AliasedItems(_),
                    ..
                }
            )
        })
    {
        for error in &prog.errors {
            if error.message == member_error && member_span.is_some() {
                continue;
            }
            if misspelled.iter().any(|one| one.message == error.message)
                || error.message.starts_with(builtin_imports::BARE_PREFIX)
            {
                continue;
            }
            let range = doc.span_to_range(error.span);
            if !diagnostics
                .iter()
                .any(|d| d.range == range && d.message == error.message)
            {
                diagnostics.push(Diagnostic {
                    range,
                    severity: Some(DiagnosticSeverity::ERROR),
                    source: Some("mikasa".into()),
                    message: error.message.clone(),
                    ..Default::default()
                });
            }
        }
    }
    let deprecations = mikasa_syntax::deprecated::analyze(doc.source(), importer, target);
    let _ = doc.deprecations.set(deprecations.clone());
    for warning in deprecations {
        diagnostics.push(Diagnostic {
            range: doc.span_to_range(warning.span),
            severity: Some(DiagnosticSeverity::WARNING),
            source: Some("mikasa".into()),
            message: warning.message,
            tags: Some(vec![DiagnosticTag::DEPRECATED]),
            ..Default::default()
        });
    }
    for d in mikasa_syntax::analyze::analyze_program_for_target(prog, target) {
        let severity = match d.severity {
            mikasa_syntax::analyze::Severity::Error => DiagnosticSeverity::ERROR,
            mikasa_syntax::analyze::Severity::Warning => DiagnosticSeverity::WARNING,
            mikasa_syntax::analyze::Severity::Hint => DiagnosticSeverity::HINT,
        };
        diagnostics.push(Diagnostic {
            range: doc.span_to_range(macro_expansion.as_ref().map_or(d.span, |expansion| {
                let span = comptime_expansion
                    .as_ref()
                    .map_or(d.span, |lowered| lowered.original_span(d.span));
                expansion.original_span(span)
            })),
            severity: Some(severity),
            source: Some("mikasa".to_string()),
            message: d.message,
            tags: if severity == DiagnosticSeverity::HINT {
                Some(vec![DiagnosticTag::UNNECESSARY])
            } else {
                None
            },
            ..Default::default()
        });
    }

    // Unresolved-import warnings: flag any `import … from <module>` whose
    // module isn't std/cstd, a sibling file, or a declared dependency.
    let selected_imports;
    let imports = if has_identity_source {
        doc.imports()
    } else {
        selected_imports = imports::parse_imports(&without_needs);
        &selected_imports
    };
    let mut resolver = imports::Resolver::new(dir);
    let mut local_visibility = std::collections::HashMap::new();
    for imp in imports {
        let resolution = resolver.lookup(&imp.module);
        let bare = (!builtin_imports::is_bare_utility(&imp.module)
            || matches!(resolution, imports::Resolution::Stdlib))
        .then(|| builtin_imports::bare_message(&imp.module))
        .flatten();
        if let Some(message) = bare {
            diagnostics.push(Diagnostic {
                range: doc.span_to_range(imp.module_span),
                severity: Some(DiagnosticSeverity::ERROR),
                source: Some("mikasa".to_string()),
                message,
                ..Default::default()
            });
        } else if !resolution.is_found() {
            let reserved = imp.module.starts_with('@');
            let message = if reserved {
                builtin_imports::unknown_message(&imp.module)
            } else {
                format!("import `{}` not found - not std/cstd, no sibling file, and not in properties.kson. Run `mikasa install {}` to add it.", imp.module, imp.module)
            };
            diagnostics.push(Diagnostic {
                range: doc.span_to_range(imp.module_span),
                severity: Some(if reserved {
                    DiagnosticSeverity::ERROR
                } else {
                    DiagnosticSeverity::WARNING
                }),
                source: Some("mikasa".to_string()),
                message,
                ..Default::default()
            });
        } else if matches!(resolution, imports::Resolution::Local(_)) && imp.named {
            if let Some(importer) = importer {
                let visibility = local_visibility
                    .entry(imp.module.clone())
                    .or_insert_with(|| {
                        imports::local_module_visibility(&imp.module, importer, target)
                    });
                if let Some((module, same_crate)) = visibility {
                    for (name, span) in &imp.names {
                        if let Some(decl) = module.declarations.get(name) {
                            if !module.is_exported(name, *same_crate) {
                                let reason = match decl.visibility {
                                    mikasa_syntax::visibility::Visibility::Crate => {
                                        "crate-local (pub(crate))"
                                    }
                                    mikasa_syntax::visibility::Visibility::Private => {
                                        "explicitly private"
                                    }
                                    mikasa_syntax::visibility::Visibility::Default => {
                                        "private by default"
                                    }
                                    mikasa_syntax::visibility::Visibility::Public => continue,
                                };
                                diagnostics.push(Diagnostic {
                                    range: doc.span_to_range(*span),
                                    severity: Some(DiagnosticSeverity::ERROR),
                                    source: Some("mikasa".into()),
                                    message: format!(
                                        "`{name}` is {reason} in `{}` and cannot be imported here",
                                        imp.module
                                    ),
                                    ..Default::default()
                                });
                            }
                        } else {
                            diagnostics.push(Diagnostic {
                                range: doc.span_to_range(*span),
                                severity: Some(DiagnosticSeverity::ERROR),
                                source: Some("mikasa".into()),
                                message: format!(
                                    "module `{}` does not declare imported name `{name}`",
                                    imp.module
                                ),
                                ..Default::default()
                            });
                        }
                    }
                }
            }
        } else if imp.module.starts_with('@') && imp.named {
            if let Some(lib) = builtin_catalog::get(&imp.module) {
                for (name, span) in &imp.names {
                    if let Some(message) = lib.missing_export(name) {
                        diagnostics.push(Diagnostic {
                            range: doc.span_to_range(*span),
                            severity: Some(if lib.closed_exports {
                                DiagnosticSeverity::ERROR
                            } else {
                                DiagnosticSeverity::WARNING
                            }),
                            source: Some("mikasa".into()),
                            message: format!("{message} in `{}`", imp.module),
                            ..Default::default()
                        });
                    }
                }
            }
        }
    }

    diagnostics
}

async fn blocking_cache<T: Send + 'static>(
    doc: Arc<Document>,
    analyze: impl FnOnce(&Document) -> T + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(move || analyze(&doc))
        .await
        .map_err(|_| tower_lsp::jsonrpc::Error::internal_error())
}

#[tower_lsp::async_trait]
impl LanguageServer for Backend {
    async fn initialize(&self, params: InitializeParams) -> Result<InitializeResult> {
        let target = editor_target(params.initialization_options.as_ref())
            .map_err(tower_lsp::jsonrpc::Error::invalid_params)?;
        *self.target.write().unwrap() = target;
        let watch = params
            .capabilities
            .workspace
            .as_ref()
            .and_then(|w| w.did_change_watched_files.as_ref())
            .and_then(|w| w.dynamic_registration)
            .unwrap_or(false);
        self.watch_files
            .store(watch, std::sync::atomic::Ordering::SeqCst);
        Ok(InitializeResult {
            server_info: Some(ServerInfo {
                name: "mikasa-lsp".to_string(),
                version: Some(env!("CARGO_PKG_VERSION").to_string()),
            }),
            capabilities: ServerCapabilities {
                position_encoding: Some(PositionEncodingKind::UTF16),
                text_document_sync: Some(TextDocumentSyncCapability::Options(
                    TextDocumentSyncOptions {
                        open_close: Some(true),
                        change: Some(TextDocumentSyncKind::INCREMENTAL),
                        save: Some(TextDocumentSyncSaveOptions::Supported(true)),
                        ..Default::default()
                    },
                )),
                document_symbol_provider: Some(OneOf::Left(true)),
                code_action_provider: Some(CodeActionProviderCapability::Simple(true)),
                hover_provider: Some(HoverProviderCapability::Simple(true)),
                inlay_hint_provider: Some(OneOf::Left(true)),
                completion_provider: Some(CompletionOptions {
                    // `.` for member access, `:` for `Type::static` access.
                    // (`:` triggers on every keystroke of `::`, but the
                    // handler returns nothing when the prefix isn't
                    // actually a `Type::` expression, so it's harmless.)
                    trigger_characters: Some(vec![
                        ":".to_string(),
                        ".".to_string(),
                        "@".to_string(),
                    ]),
                    ..Default::default()
                }),
                signature_help_provider: Some(SignatureHelpOptions {
                    trigger_characters: Some(vec!["(".to_string(), ",".to_string()]),
                    retrigger_characters: None,
                    work_done_progress_options: Default::default(),
                }),
                definition_provider: Some(OneOf::Left(true)),
                folding_range_provider: Some(FoldingRangeProviderCapability::Simple(true)),
                document_formatting_provider: Some(OneOf::Left(true)),
                semantic_tokens_provider: Some(
                    SemanticTokensServerCapabilities::SemanticTokensOptions(
                        SemanticTokensOptions {
                            legend: SemanticTokensLegend {
                                token_types: vec![
                                    SemanticTokenType::KEYWORD,
                                    SemanticTokenType::FUNCTION,
                                    SemanticTokenType::TYPE,
                                    SemanticTokenType::VARIABLE,
                                    SemanticTokenType::NUMBER,
                                    SemanticTokenType::STRING,
                                    SemanticTokenType::COMMENT,
                                    SemanticTokenType::OPERATOR,
                                    SemanticTokenType::MACRO,
                                ],
                                token_modifiers: vec![],
                            },
                            full: Some(SemanticTokensFullOptions::Bool(true)),
                            range: Some(false),
                            ..Default::default()
                        },
                    ),
                ),
                ..Default::default()
            },
        })
    }

    async fn initialized(&self, _: InitializedParams) {
        if self.watch_files.load(std::sync::atomic::Ordering::SeqCst) {
            let client = self.client.clone();
            tokio::spawn(async move {
                let watchers = ["**/*.mika", "**/*.crs", "**/properties.kson"]
                    .into_iter()
                    .map(|glob| FileSystemWatcher {
                        glob_pattern: GlobPattern::String(glob.into()),
                        kind: None,
                    })
                    .collect();
                let options = DidChangeWatchedFilesRegistrationOptions { watchers };
                let _ = client
                    .register_capability(vec![Registration {
                        id: "mikasa-watch".into(),
                        method: "workspace/didChangeWatchedFiles".into(),
                        register_options: serde_json::to_value(options).ok(),
                    }])
                    .await;
            });
        }
        self.client
            .log_message(
                MessageType::INFO,
                format!(
                    "mikasa-lsp initialized — cstd loaded {} fns",
                    CSTD_FNS.len()
                ),
            )
            .await;
    }

    async fn shutdown(&self) -> Result<()> {
        Ok(())
    }

    async fn did_open(&self, params: DidOpenTextDocumentParams) {
        let _serial = self.document_events.lock().await;
        let uri = params.text_document.uri;
        let doc = self.docs.open(
            uri.clone(),
            params.text_document.text,
            params.text_document.version,
        );
        self.schedule_diagnostics(uri.clone(), &doc, false);
        self.refresh_dependents(Some(uri));
    }

    async fn did_save(&self, _: DidSaveTextDocumentParams) {
        crate::docs::bump_generation();
        self.refresh_dependents(None);
    }

    async fn did_change_watched_files(&self, _: DidChangeWatchedFilesParams) {
        crate::docs::bump_generation();
        self.refresh_dependents(None);
    }

    async fn did_change(&self, params: DidChangeTextDocumentParams) {
        let _serial = self.document_events.lock().await;
        let uri = params.text_document.uri;
        if let Some(doc) =
            self.docs
                .change(&uri, params.text_document.version, params.content_changes)
        {
            self.schedule_diagnostics(uri.clone(), &doc, true);
            self.refresh_dependents(Some(uri));
        }
    }

    async fn did_close(&self, params: DidCloseTextDocumentParams) {
        let _serial = self.document_events.lock().await;
        let uri = params.text_document.uri;
        if let Some(closed) = self.docs.close(&uri) {
            self.refresh_dependents(None);
            // Close of an old session must not clear a reopened document.
            if self.docs.get(&uri).is_none() {
                self.client
                    .publish_diagnostics(uri, Vec::new(), Some(closed.version))
                    .await;
            }
        }
    }

    async fn document_symbol(
        &self,
        params: DocumentSymbolParams,
    ) -> Result<Option<DocumentSymbolResponse>> {
        let uri = params.text_document.uri;
        let Some(doc) = self.docs.get(&uri) else {
            return Ok(None);
        };

        #[allow(deprecated)]
        let symbols: Vec<DocumentSymbol> = doc
            .parsed()
            .nodes
            .iter()
            .map(|n| {
                let (name, kind, detail) = match n {
                    AstNode::Function {
                        name,
                        params,
                        return_type,
                        ..
                    } => (
                        name.clone(),
                        SymbolKind::FUNCTION,
                        Some(format_signature(name, params, return_type.as_deref())),
                    ),
                    AstNode::Struct { name, .. } => (name.clone(), SymbolKind::STRUCT, None),
                    AstNode::Class {
                        name, is_interface, ..
                    } => (
                        name.clone(),
                        if *is_interface {
                            SymbolKind::INTERFACE
                        } else {
                            SymbolKind::CLASS
                        },
                        None,
                    ),
                    AstNode::Impl { target, .. } => (target.clone(), SymbolKind::INTERFACE, None),
                    AstNode::Use { path, .. } => (path.clone(), SymbolKind::MODULE, None),
                    AstNode::Let { name, mutable, .. } => (
                        name.clone(),
                        if *mutable {
                            SymbolKind::VARIABLE
                        } else {
                            SymbolKind::CONSTANT
                        },
                        None,
                    ),
                };
                let range = doc.span_to_range(n.span());
                DocumentSymbol {
                    name,
                    detail,
                    kind,
                    tags: None,
                    deprecated: None,
                    range,
                    selection_range: range,
                    children: None,
                }
            })
            .collect();

        Ok(Some(DocumentSymbolResponse::Nested(symbols)))
    }

    async fn folding_range(&self, params: FoldingRangeParams) -> Result<Option<Vec<FoldingRange>>> {
        let Some(doc) = self.docs.get(&params.text_document.uri) else {
            return Ok(None);
        };
        let ranges = if let Some(ranges) = doc.folding.get() {
            ranges.clone()
        } else {
            blocking_cache(doc, |d| d.folding.get_or_init(|| folding_ranges(d)).clone()).await?
        };
        Ok(Some(ranges))
    }

    async fn formatting(&self, params: DocumentFormattingParams) -> Result<Option<Vec<TextEdit>>> {
        let Some(doc) = self.docs.get(&params.text_document.uri) else {
            return Ok(None);
        };
        let text = doc.source();
        let end = doc.byte_to_position_pub(text.len());
        let formatted = format_source(text);
        if formatted == text {
            return Ok(Some(vec![]));
        }
        Ok(Some(vec![TextEdit {
            range: Range {
                start: Position {
                    line: 0,
                    character: 0,
                },
                end,
            },
            new_text: formatted,
        }]))
    }

    async fn semantic_tokens_full(
        &self,
        params: SemanticTokensParams,
    ) -> Result<Option<SemanticTokensResult>> {
        let Some(doc) = self.docs.get(&params.text_document.uri) else {
            return Ok(None);
        };
        let data = if let Some(data) = doc.semantic.get() {
            data.clone()
        } else {
            blocking_cache(doc, |d| {
                d.semantic.get_or_init(|| semantic_tokens(d)).clone()
            })
            .await?
        };
        Ok(Some(SemanticTokensResult::Tokens(SemanticTokens {
            result_id: None,
            data,
        })))
    }

    async fn inlay_hint(&self, params: InlayHintParams) -> Result<Option<Vec<InlayHint>>> {
        let Some(doc) = self.docs.get(&params.text_document.uri) else {
            return Ok(None);
        };
        let start = position_to_byte(&doc.text, params.range.start).unwrap_or(0);
        let end = position_to_byte(&doc.text, params.range.end).unwrap_or(doc.source().len());
        let found = blocking_cache(doc.clone(), move |d| infer::type_hints(d, start, end)).await?;
        let hints = found
            .into_iter()
            .take(2000)
            .map(|(at, ty)| InlayHint {
                position: doc.byte_to_position_pub(at),
                label: InlayHintLabel::String(format!(": {}", infer::short_type(&ty))),
                kind: Some(InlayHintKind::TYPE),
                text_edits: None,
                tooltip: Some(InlayHintTooltip::String(ty)),
                padding_left: None,
                padding_right: None,
                data: None,
            })
            .collect();
        Ok(Some(hints))
    }

    async fn hover(&self, params: HoverParams) -> Result<Option<Hover>> {
        let uri = params
            .text_document_position_params
            .text_document
            .uri
            .clone();
        let pos = params.text_document_position_params.position;

        let Some(doc) = self.docs.get(&uri) else {
            return Ok(None);
        };
        let Some(word) = word_at(&doc.text, pos) else {
            return Ok(None);
        };

        if word == "@deprecated" {
            return Ok(Some(markdown_hover("Mark a named declaration deprecated: `@deprecated`, `@deprecated()` or `@deprecated(\"replacement\")`. Uses warn; declaration does not change runtime behavior.".into(),None)));
        }
        if let Some(byte) = position_to_byte(&doc.text, pos) {
            let target = *self.target.read().unwrap();
            if let Some(w) = doc
                .deprecations
                .get_or_init(|| {
                    mikasa_syntax::deprecated::analyze(
                        doc.source(),
                        uri.to_file_path().ok().as_deref(),
                        target,
                    )
                })
                .iter()
                .find(|w| w.span.contains(byte as u32))
                .cloned()
            {
                return Ok(Some(markdown_hover(
                    w.message,
                    Some(doc.span_to_range(w.span)),
                )));
            }
        }
        if let Some(name) = word.strip_prefix('@') {
            let byte = position_to_byte(&doc.text, pos).unwrap_or(usize::MAX) as u32;
            if !doc
                .imports()
                .iter()
                .any(|imp| imp.module_span.contains(byte))
            {
                if name == "propertyWrapper" {
                    return Ok(Some(markdown_hover("`@propertyWrapper(field, class, struct)` — declare allowed wrapper targets on an integer transform function.".into(),None)));
                }
                if let Some(w) = mikasa_syntax::property_wrappers::wrapper_info(doc.source())
                    .into_iter()
                    .find(|w| w.name == name)
                {
                    return Ok(Some(markdown_hover(
                        format!(
                            "`@{}({})`\n\nChecked integer property wrapper. Allowed targets: {}.",
                            w.name,
                            w.parameters.join(", "),
                            w.targets.join(", ")
                        ),
                        None,
                    )));
                }
            }
        }
        if let Some(hover) = managed_member_hover(&doc, pos, &word) {
            return Ok(Some(hover));
        }

        // Only a loop header is a keyword. A function or method named
        // `repeat` should keep its normal hover, even in the same file.
        let repeat_loop = word == "repeat"
            && position_to_byte(&doc.text, pos).is_some_and(|byte| {
                let tokens = doc.lexemes();
                let index = tokens.partition_point(|(_, span)| span.start <= byte);
                tokens[..index].last().is_some_and(|(token, span)| {
                    byte <= span.end
                        && token.kind == mikasa_syntax::tokenizer::kind::TokenKind::For
                        && token.value == "repeat"
                })
            });
        // Contract words are identifiers until a clause or `old(...)` uses them.
        let contract_word = matches!(
            word.as_str(),
            "requires" | "ensures" | "ghost" | "invariant" | "old"
        ) && position_to_byte(&doc.text, pos)
            .is_some_and(|byte| contract_token_at(doc.lexemes(), byte, &word));

        let byte = position_to_byte(&doc.text, pos).unwrap_or(0);
        let access = infer::is_access(&doc, byte);
        if access {
            let engine = infer::analyze(&doc, byte);
            if let Some(owner) = engine.receiver.as_deref().map(locals::bare) {
                if let Some(hover) = class_hover(&doc, owner, &word) {
                    return Ok(Some(hover));
                }
            }
            if let Some(value) = engine
                .member
                .as_ref()
                .and_then(|m| infer::member_markdown(&doc, m, &word))
            {
                return Ok(Some(markdown_hover(value, None)));
            }
        }

        // A local or a member access takes precedence over a same-named import.
        let member_access = access || is_member_access(&doc.text, pos);
        if member_access && member_receiver_type(&doc, pos, &word).is_some() {
            if let Some(hover) = member_hover(&doc, pos, &word) {
                return Ok(Some(hover));
            }
        }
        if !repeat_loop && !contract_word && !member_access && builtin_info(&word).is_none() {
            let byte = position_to_byte(&doc.text, pos).unwrap_or(usize::MAX) as u32;
            let in_import = doc.imports().iter().any(|imp| {
                imp.module_span.contains(byte) || imp.list_span.is_some_and(|l| l.contains(byte))
            });
            if !in_import {
                if let Some(value) = infer::member_declaration_at(&doc, byte as usize) {
                    return Ok(Some(markdown_hover(value, None)));
                }
                if let Some(local) = locals_at(&doc, pos)
                    .into_iter()
                    .find(|l| l.name == word && (word != "self" || l.ty.is_some()))
                {
                    return Ok(Some(local_hover(&doc, pos, &local)));
                }
                if let Some(node) = declaration(&doc.parsed().nodes, &word) {
                    let value = match node {
                        AstNode::Struct { .. } => infer::declaration_in(&doc, &word)
                            .unwrap_or_else(|| declaration_markdown(&doc, node)),
                        _ => declaration_markdown(&doc, node),
                    };
                    return Ok(Some(markdown_hover(value, None)));
                }
                if imported_symbol(&doc, &word, doc_dir(&doc)).is_none() {
                    if let Some(value) = infer::declaration_markdown_at(&doc, byte as usize, &word)
                    {
                        return Ok(Some(markdown_hover(value, None)));
                    }
                }
            }
        }

        // 0. Import targets: hovering the module of an `import … from <mod>`
        //    describes where it resolves (stdlib / cstd / local file / crate /
        //    not found); hovering an imported name says where it came from.
        if !repeat_loop && !contract_word {
            let dir = imports::dir_of_uri(&uri);
            let byte = position_to_byte(&doc.text, pos).unwrap_or(usize::MAX) as u32;
            for imp in doc.imports() {
                if imp.module_span.contains(byte) && imp.module.starts_with('@') {
                    let value = if builtin_imports::resolve(&imp.module).is_some() {
                        module_markdown(&imp.module)
                    } else {
                        builtin_imports::unknown_message(&imp.module)
                    };
                    return Ok(Some(markdown_hover(
                        value,
                        Some(doc.span_to_range(imp.module_span)),
                    )));
                }
            }
            if let Some((module, export, source)) = local_import(&doc, &word) {
                if let Some(node) = declaration(&source.parsed().nodes, &export) {
                    let mut value = declaration_markdown(&source, node);
                    value.push_str(&format!("\n\nFrom `{}`.", module.module));
                    return Ok(Some(markdown_hover(value, None)));
                }
            }
            if let Some((module, symbol)) = imported_symbol(&doc, &word, dir.as_deref()) {
                let mut description = symbol_markdown(module, symbol);
                if word != symbol.name {
                    description =
                        format!("**{word}** (alias of **{}**)\n\n{description}", symbol.name);
                }
                return Ok(Some(markdown_hover(description, None)));
            }
            for imp in doc.imports() {
                if imp.module == word {
                    let res = imports::resolve(&imp.module, dir.as_deref());
                    let mut value = res.describe(&imp.module);
                    if let Some(warning) = mikasa_syntax::ext::stdlib_deprecation(&imp.module) {
                        value = format!("**Deprecated.** {warning}\n\n{value}");
                    }
                    return Ok(Some(Hover {
                        contents: HoverContents::Markup(MarkupContent {
                            kind: MarkupKind::Markdown,
                            value,
                        }),
                        range: Some(doc.span_to_range(imp.module_span)),
                    }));
                }
                if let Some((export, name, span)) =
                    imp.local_bindings().find(|(_, local, _)| *local == word)
                {
                    let res = imports::resolve(&imp.module, dir.as_deref());
                    let alias = if export == name {
                        String::new()
                    } else {
                        format!(" (alias of `{export}`)")
                    };
                    let status = if res.is_found() {
                        ""
                    } else {
                        " — ⚠️ module not found"
                    };
                    return Ok(Some(Hover {
                        contents: HoverContents::Markup(MarkupContent {
                            kind: MarkupKind::Markdown,
                            value: format!(
                                "**`{name}`**{alias} — imported from `{}`{status}.\n\n{}",
                                imp.module,
                                res.describe(&imp.module)
                            ),
                        }),
                        range: Some(doc.span_to_range(span)),
                    }));
                }
            }
        }

        // 1. Built-in keyword/type cheatsheet.
        if let Some(info) = builtin_info(&word).filter(|_| {
            (word != "repeat" || repeat_loop)
                && (!matches!(
                    word.as_str(),
                    "requires" | "ensures" | "ghost" | "invariant" | "old"
                ) || contract_word)
        }) {
            return Ok(Some(Hover {
                contents: HoverContents::Markup(MarkupContent {
                    kind: MarkupKind::Markdown,
                    value: info,
                }),
                range: None,
            }));
        }

        if !member_access {
            if let Some(node) = declaration(&doc.parsed().nodes, &word) {
                return Ok(Some(markdown_hover(declaration_markdown(&doc, node), None)));
            }
            if word == "println" {
                return Ok(Some(markdown_hover(
                    "```mikasa\nprintln(values...)\n```\n\nPrints values followed by a newline."
                        .into(),
                    None,
                )));
            }
        }

        // 2. Rust prelude (Some/None/Ok/Err, Option, Result, String, Vec,
        //    HashMap, println!, format!, vec!, primitive types, …).
        //    Hover lookup tries both `name` and `name!` so the user can
        //    hover the bare identifier `println` or the macro form.
        if let Some(item) =
            rust_prelude::lookup(&word).or_else(|| rust_prelude::lookup(&format!("{}!", word)))
        {
            return Ok(Some(Hover {
                contents: HoverContents::Markup(MarkupContent {
                    kind: MarkupKind::Markdown,
                    value: format!("```rust\n{}\n```\n\n{}", item.detail, item.doc),
                }),
                range: None,
            }));
        }

        // 3. cstd function?
        if let Some(f) = CSTD_FNS.iter().find(|f| f.name == word) {
            return Ok(Some(Hover {
                contents: HoverContents::Markup(MarkupContent {
                    kind: MarkupKind::Markdown,
                    value: format!("```mikasa\n{}\n```\n\nFrom `cstd`.", f.signature),
                }),
                range: None,
            }));
        }

        // 4. Enums, traits and aliases declared in this file.
        if !member_access {
            if let Some(value) = program_declaration_markdown(&doc, &word) {
                return Ok(Some(markdown_hover(value, None)));
            }
        }

        // 5. Member access: `Type::word`, `Type::new(...).word`, or
        //    `instance.word`. The receiver may resolve to a class defined
        //    in the file OR to a stdlib type (`String`, `Vec`, …) — try
        //    both tables.
        if let Some(hover) = member_hover(&doc, pos, &word) {
            return Ok(Some(hover));
        }

        // 6. Best-effort fallback: a method name unique across all classes
        //    in the file, hovered without a clear receiver. Common case:
        //    the user hovers a method declaration line.
        for n in &doc.parsed().nodes {
            if let AstNode::Class {
                name: cname,
                members,
                ..
            } = n
            {
                if let Some(hover) = hover_for_member(cname, members, &word) {
                    return Ok(Some(hover));
                }
            }
        }

        // 7. Local binding (let/mut) or function parameter — shows the
        //    inferred type so hovering `abs` in `mut abs = x < 0 ? -x : x`
        //    surfaces something rather than nothing.
        if let Some(hover) = local_binding_hover(&doc, pos, &word) {
            return Ok(Some(hover));
        }

        Ok(None)
    }

    async fn completion(&self, params: CompletionParams) -> Result<Option<CompletionResponse>> {
        let uri = params.text_document_position.text_document.uri;
        let pos = params.text_document_position.position;
        let trigger = params
            .context
            .and_then(|c| c.trigger_character)
            .unwrap_or_default();
        let Some(doc) = self.docs.get(&uri) else {
            return Ok(None);
        };
        completion_items(&doc, &uri, pos, *self.target.read().unwrap(), &trigger)
            .map(|items| items.map(CompletionResponse::Array))
    }

    async fn code_action(&self, params: CodeActionParams) -> Result<Option<CodeActionResponse>> {
        let uri = params.text_document.uri;
        let Some(doc) = self.docs.get(&uri) else {
            return Ok(None);
        };
        let actions = code_actions(&doc, &uri, params.range);
        Ok((!actions.is_empty()).then_some(actions))
    }

    async fn signature_help(&self, params: SignatureHelpParams) -> Result<Option<SignatureHelp>> {
        let uri = params.text_document_position_params.text_document.uri;
        let pos = params.text_document_position_params.position;
        let Some(doc) = self.docs.get(&uri) else {
            return Ok(None);
        };

        // Walk back from cursor to find the enclosing `(` and the call name.
        let Some((call_name, active_param)) = call_context_at(&doc.text, pos) else {
            return Ok(None);
        };

        // Lookup priority:
        //   1. cstd function (parsed from `std/cstd.crs`)
        //   2. file-local user function
        //   3. Rust prelude entry (Some/Ok/Err, println!, format!, …)
        //
        // For Rust prelude callables we only have static parameter labels,
        // so we synthesise `Param`s with empty spans/types just to drive
        // the signature_help renderer.
        let dir = imports::dir_of_uri(&uri);
        let member = callee_position(&doc, pos).and_then(
            |(at, on_colon)| -> Option<(String, Vec<ParamLabel>)> {
                let labels = |params: &[Param]| params.iter().map(ParamLabel::from_param).collect();
                if on_colon {
                    let ty = receiver_before_colons(&doc.text, at)?;
                    if let Some((_, class)) = imported_managed_class(&doc, &ty) {
                        let method = class.methods.get(&call_name)?;
                        return Some((method.signature.clone(), labels(&method.params)));
                    }
                    let module = owner_module(&doc, &ty);
                    let members = module.as_deref().unwrap_or(&doc).class_members(&ty)?;
                    members.iter().find_map(|m| match m {
                        ClassMember::Constructor { params, .. } if call_name == "new" => Some((
                            format_method_signature("new", params, Some(&ty)),
                            labels(params),
                        )),
                        ClassMember::Method {
                            name,
                            params,
                            return_type,
                            ..
                        } if *name == call_name => Some((
                            format_method_signature(name, params, return_type.as_deref()),
                            labels(params),
                        )),
                        _ => None,
                    })
                } else {
                    let receiver = receiver_before_dot(&doc.text, at)?;
                    if let Some(ty) = managed_receiver_type(&doc, &receiver, at) {
                        let (_, class) = related_managed_class(&doc, &ty)?;
                        let method = class.methods.get(&call_name)?;
                        return Some((method.signature.clone(), labels(&method.params)));
                    }
                    let ty = member_receiver_type(&doc, at, &call_name)?;
                    let owner = locals::bare(&ty);
                    let module = owner_module(&doc, owner);
                    if let Some(members) = module.as_deref().unwrap_or(&doc).class_members(owner) {
                        if let Some(found) = members.iter().find_map(|m| match m {
                            ClassMember::Method {
                                name,
                                params,
                                return_type,
                                ..
                            } if *name == call_name => Some((
                                format_method_signature(name, params, return_type.as_deref()),
                                params
                                    .iter()
                                    .filter(|p| p.name != "self")
                                    .map(ParamLabel::from_param)
                                    .collect(),
                            )),
                            _ => None,
                        }) {
                            return Some(found);
                        }
                    }
                    let method = std_methods(&ty)
                        .into_iter()
                        .find(|m| m.label == call_name)?;
                    Some((
                        method.signature(Some(owner)),
                        method
                            .params()
                            .into_iter()
                            .map(|text| ParamLabel { text })
                            .collect(),
                    ))
                }
            },
        );
        let info: Option<(String, Vec<ParamLabel>)> =
            if let Some((at, _)) = callee_position(&doc, pos) {
                let inferred = || {
                    let end = position_to_byte(&doc.text, at)?;
                    let (label, params) = infer::call_signature(&doc, end, &call_name)?;
                    Some((
                        label,
                        params.into_iter().map(|text| ParamLabel { text }).collect(),
                    ))
                };
                member.or_else(inferred)
            } else {
                imported_symbol(&doc, &call_name, dir.as_deref())
                    .and_then(|(_, symbol)| {
                        Some((
                            symbol.signature.clone(),
                            symbol
                                .params
                                .as_ref()?
                                .iter()
                                .map(ParamLabel::from_param)
                                .collect(),
                        ))
                    })
                    .or_else(|| {
                        let (_, export, module) = local_import(&doc, &call_name)?;
                        match declaration(&module.parsed().nodes, &export)? {
                            node @ AstNode::Function { params, .. } => Some((
                                function_header(&module, node),
                                params.iter().map(ParamLabel::from_param).collect(),
                            )),
                            _ => None,
                        }
                    })
                    .or_else(|| {
                        CSTD_FNS.iter().find(|f| f.name == call_name).map(|f| {
                            (
                                f.signature.clone(),
                                f.params.iter().map(ParamLabel::from_param).collect(),
                            )
                        })
                    })
                    .or_else(|| {
                        doc.parsed()
                            .nodes
                            .iter()
                            .find_map(|n| match n {
                                AstNode::Function {
                                    name,
                                    params,
                                    return_type,
                                    ..
                                } if name == &call_name => Some((
                                    format_signature(name, params, return_type.as_deref()),
                                    params.iter().map(ParamLabel::from_param).collect(),
                                )),
                                _ => None,
                            })
                            .or_else(|| {
                                doc.parsed().nodes.iter().find_map(|n| match n {
                                    AstNode::Class { name, members, .. } if *name == call_name => {
                                        members.iter().find_map(|m| match m {
                                            ClassMember::Constructor { params, .. } => Some((
                                                format_method_signature(name, params, None),
                                                params.iter().map(ParamLabel::from_param).collect(),
                                            )),
                                            _ => None,
                                        })
                                    }
                                    _ => None,
                                })
                            })
                    })
                    .or_else(|| {
                        // Rust prelude — try both `name` and `name!` so it matches
                        // both `Some(` and `println(` (the `!` isn't part of the
                        // word `call_context_at` extracts).
                        let item = rust_prelude::lookup(&call_name)
                            .or_else(|| rust_prelude::lookup(&format!("{}!", call_name)))?;
                        let params = item.params?;
                        Some((
                            item.detail.to_string(),
                            params
                                .iter()
                                .map(|s| ParamLabel {
                                    text: s.to_string(),
                                })
                                .collect(),
                        ))
                    })
            };

        let Some((label, params)) = info else {
            return Ok(None);
        };

        let parameters = params
            .into_iter()
            .map(|p| ParameterInformation {
                label: ParameterLabel::Simple(p.text),
                documentation: None,
            })
            .collect();

        Ok(Some(SignatureHelp {
            signatures: vec![SignatureInformation {
                label,
                documentation: None,
                parameters: Some(parameters),
                active_parameter: Some(active_param),
            }],
            active_signature: Some(0),
            active_parameter: Some(active_param),
        }))
    }

    async fn goto_definition(
        &self,
        params: GotoDefinitionParams,
    ) -> Result<Option<GotoDefinitionResponse>> {
        let uri = params.text_document_position_params.text_document.uri;
        let pos = params.text_document_position_params.position;
        let Some(doc) = self.docs.get(&uri) else {
            return Ok(None);
        };
        let Some(word) = word_at(&doc.text, pos) else {
            return Ok(None);
        };

        Ok(definition(&doc, &uri, pos, &word).map(GotoDefinitionResponse::Scalar))
    }
}

/// Hover for a member access on a file class, imported type or stdlib type.
fn class_hover(doc: &Document, owner: &str, word: &str) -> Option<Hover> {
    let owner = owner.to_owned();
    let module = owner_module(doc, &owner);
    let owner_doc = module.as_deref().unwrap_or(doc);
    if let Some(members) = owner_doc.class_members(&owner) {
        // Constructor lookup: `ClassName::new` → the synthesised
        // `new` from the Mikasa-syntax constructor.
        if word == "new" {
            if let Some(ClassMember::Constructor { params, .. }) = members
                .iter()
                .find(|m| matches!(m, ClassMember::Constructor { .. }))
            {
                let sig = format_method_signature("new", params, Some(&owner));
                return Some(markdown_hover(
                    format!("```mikasa\n{sig}\n```\n\nConstructor for `{owner}`."),
                    None,
                ));
            }
        }
        if let Some(mut hover) = hover_for_member(&owner, members, word) {
            let span = members.iter().find_map(|m| match m {
                ClassMember::Field { name, span, .. } | ClassMember::Method { name, span, .. }
                    if name == word =>
                {
                    Some(*span)
                }
                _ => None,
            });
            if let (Some(span), HoverContents::Markup(content)) = (span, &mut hover.contents) {
                if let Some(comment) = owner_doc.preceding_doc_comment(span) {
                    content.value.push_str(&format!("\n\n{comment}"));
                }
            }
            return Some(hover);
        }
    }
    None
}

fn member_hover(doc: &Document, pos: Position, word: &str) -> Option<Hover> {
    let receiver_type = member_receiver_type(doc, pos, word)?;
    let owner = locals::bare(&receiver_type).to_owned();
    if let Some(hover) = class_hover(doc, &owner, word) {
        return Some(hover);
    }
    if let Some(field) = fields_of(doc, &owner).into_iter().find(|f| f.name == word) {
        return Some(markdown_hover(
            format!(
                "```mikasa\n{}\n```\n\nField on `{owner}`.",
                format_param(&field)
            ),
            None,
        ));
    }
    let method = std_methods(&receiver_type)
        .into_iter()
        .find(|m| m.label == word)?;
    Some(markdown_hover(
        format!(
            "```mikasa\n{}\n```\n\n{}\n\nOn `{receiver_type}`.",
            method.signature(Some(&owner)),
            method.doc
        ),
        None,
    ))
}

/// Quick fixes for the spelling errors under `range`.
fn code_actions(doc: &Document, uri: &Url, range: Range) -> CodeActionResponse {
    let accesses = mikasa_syntax::module_access::colon_accesses(doc.source());
    let span = |start: usize, end: usize| {
        doc.span_to_range(Span {
            start: start as u32,
            end: end as u32,
        })
    };
    let fix = |title: String, edits: Vec<TextEdit>, diagnostics: Vec<Diagnostic>| {
        CodeActionOrCommand::CodeAction(CodeAction {
            title,
            kind: Some(CodeActionKind::QUICKFIX),
            diagnostics: Some(diagnostics),
            edit: Some(WorkspaceEdit {
                changes: Some([(uri.clone(), edits)].into_iter().collect()),
                ..Default::default()
            }),
            is_preferred: Some(true),
            ..Default::default()
        })
    };
    let dot = |a: &mikasa_syntax::module_access::ColonAccess| TextEdit {
        range: span(a.separator, a.separator + 2),
        new_text: ".".into(),
    };
    let mut actions = Vec::new();
    for a in &accesses {
        let at = span(a.start, a.end);
        if at.end < range.start || range.end < at.start {
            continue;
        }
        let diagnostic = Diagnostic {
            range: at,
            severity: Some(DiagnosticSeverity::ERROR),
            source: Some("mikasa".into()),
            message: a.message(),
            ..Default::default()
        };
        actions.push(fix(
            format!("Replace with `{}.{}`", a.module, a.member),
            vec![dot(a)],
            vec![diagnostic],
        ));
    }
    if !actions.is_empty() && accesses.len() > 1 {
        let mut all = fix(
            "Use `.` for every module access in this file".into(),
            accesses.iter().map(dot).collect(),
            Vec::new(),
        );
        if let CodeActionOrCommand::CodeAction(action) = &mut all {
            action.is_preferred = Some(false);
        }
        actions.push(all);
    }
    actions
}

fn inferred_members(doc: &Document, pos: Position) -> Option<Vec<CompletionItem>> {
    let byte = position_to_byte(&doc.text, pos)?;
    let ty = infer::receiver_before(doc, byte)?;
    let owner = locals::bare(&ty);
    if let Some((module, class)) = related_managed_class(doc, owner) {
        let export = canonical_managed_type(module, class, owner);
        let mut items: Vec<_> = class
            .methods
            .values()
            .filter(|method| !method.is_static)
            .map(|method| managed_method_completion(module, export, method))
            .collect();
        if builtin_imports::bundled_module(module) == Some("time") {
            items.extend(field_completions(doc, owner));
        }
        return Some(items);
    }
    let module = owner_module(doc, owner);
    let owner_doc = module.as_deref().unwrap_or(doc);
    if let Some(members) = owner_doc.class_members(owner) {
        return Some(
            members
                .iter()
                .filter_map(member_to_completion)
                .map(|mut item| {
                    if let Some(note) = mikasa_syntax::deprecated::member_note(
                        owner_doc.source(),
                        owner,
                        &item.label,
                    ) {
                        mark_deprecated_completion(&mut item, &note);
                    }
                    item
                })
                .collect(),
        );
    }
    infer::completions(doc, &ty).or_else(|| {
        let fields = field_completions(doc, owner);
        (!fields.is_empty()).then_some(fields)
    })
}

fn completion_items(
    doc: &Document,
    uri: &Url,
    pos: Position,
    target: ConfigTarget<'_>,
    trigger: &str,
) -> Result<Option<Vec<CompletionItem>>> {
    let importer = uri.to_file_path().ok();
    if let Some(items) = import_completions(doc, pos, target, importer.as_deref()) {
        return Ok(Some(items));
    }
    if let Some(items) = wrapper_completions(doc, pos) {
        return Ok(Some(items));
    }
    if let Some(items) = crate::sql::completions(doc, pos) {
        return Ok(Some(items));
    }
    if in_comment_or_string(doc, pos) {
        return Ok(None);
    }
    if let Some(items) =
        position_to_byte(&doc.text, pos).and_then(|b| infer::module_completions(doc, b))
    {
        return Ok(Some(items));
    }
    // Member access: offer only the receiver's members.
    if let Some(items) = inferred_members(doc, pos) {
        return Ok(Some(items));
    }
    if let Some(receiver) = receiver_before_dot(&doc.text, pos) {
        if let Some(items) = members_of(doc, &receiver, pos) {
            return Ok(Some(items));
        }
    }
    if let Some(items) =
        position_to_byte(&doc.text, pos).and_then(|b| infer::module_completions(doc, b))
    {
        return Ok(Some(items));
    }
    // Static member access: `ClassName::<cursor>`.
    if let Some(class_name) = receiver_before_colons(&doc.text, pos) {
        if let Some(items) = static_members_of(doc, &class_name, target) {
            return Ok(Some(items));
        }
        return Ok(None);
    }
    // `:` is only a trigger for static member access.
    if trigger == ":" {
        return Ok(None);
    }

    let mut items: Vec<CompletionItem> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut push = |items: &mut Vec<CompletionItem>, mut item: CompletionItem, rank: u8| {
        if !seen.insert(item.label.clone()) {
            return;
        }
        if item.sort_text.is_none() {
            item.sort_text = Some(format!("{rank}{}", item.label));
        }
        items.push(item);
    };

    let here = position_to_byte(&doc.text, pos).unwrap_or(usize::MAX) as u32;
    for local in locals_at(doc, pos) {
        // Do not suggest the binding currently being declared.
        if local.kind != locals::LocalKind::Parameter
            && local.span.start <= here
            && here <= local.span.end
            && !doc
                .source()
                .get(local.span.start as usize..here as usize)
                .is_some_and(|text| text.contains('='))
        {
            continue;
        }
        let detail = local
            .ty
            .clone()
            .map(|ty| format!("{}: {ty}", local.name))
            .unwrap_or_else(|| local.name.clone());
        push(
            &mut items,
            CompletionItem {
                label: local.name.clone(),
                kind: Some(CompletionItemKind::VARIABLE),
                detail: Some(detail),
                ..Default::default()
            },
            0,
        );
    }
    if let Some(class) = enclosing_class(doc, pos) {
        for member in doc.class_members(&class).unwrap_or_default() {
            if matches!(member, ClassMember::Field { .. }) {
                if let Some(item) = member_to_completion(member) {
                    push(&mut items, item, 0);
                }
            }
        }
    }

    for n in &doc.parsed().nodes {
        if let Some(item) = declaration_completion(doc, n, n.label()) {
            push(&mut items, item, 1);
        }
    }
    let declares_types = ["enum ", "trait ", "type "]
        .iter()
        .any(|word| doc.source().contains(word));
    let program_items = if declares_types {
        doc.program().items.as_slice()
    } else {
        &[]
    };
    for item in program_items {
        use mikasa_syntax::program::Item;
        if let Item::Enum { name, .. } | Item::Trait { name, .. } | Item::TypeAlias { name, .. } =
            item
        {
            push(
                &mut items,
                CompletionItem {
                    label: name.clone(),
                    kind: Some(CompletionItemKind::STRUCT),
                    ..Default::default()
                },
                1,
            );
        }
    }

    let dir = imports::dir_of_uri(uri);
    let mut resolver = imports::Resolver::new(dir.as_deref());
    for imp in doc.imports() {
        let resolution = resolver.lookup(&imp.module).clone();
        if !matches!(
            resolution,
            imports::Resolution::Stdlib | imports::Resolution::Cstd
        ) {
            if let Some(module) = doc.local_module(&imp.module) {
                let visibility = importer
                    .as_deref()
                    .and_then(|path| imports::local_module_visibility(&imp.module, path, target));
                let exported = |name: &str| {
                    visibility
                        .as_ref()
                        .is_none_or(|(v, same)| v.is_exported(name, *same))
                };
                let bindings: Vec<(&str, &str)> = if imp.glob {
                    module
                        .parsed()
                        .nodes
                        .iter()
                        .filter(|n| declaration(std::slice::from_ref(n), n.label()).is_some())
                        .map(|n| (n.label(), n.label()))
                        .collect()
                } else if imp.named {
                    imp.local_bindings()
                        .map(|(export, local, _)| (export, local))
                        .collect()
                } else {
                    Vec::new()
                };
                for (export, local) in bindings {
                    if !exported(export) {
                        continue;
                    }
                    if let Some(item) = declaration(&module.parsed().nodes, export)
                        .and_then(|node| declaration_completion(&module, node, local))
                    {
                        push(&mut items, item, 2);
                    }
                }
            } else if imp.named && resolution.is_found() {
                for (export, local, _) in imp.local_bindings() {
                    push(
                        &mut items,
                        CompletionItem {
                            label: local.to_owned(),
                            kind: Some(CompletionItemKind::REFERENCE),
                            detail: Some(if export == local {
                                format!("from {}", imp.module)
                            } else {
                                format!("alias of {export} from {}", imp.module)
                            }),
                            ..Default::default()
                        },
                        2,
                    );
                }
            }
            continue;
        }
        if !imp.named && !imp.glob {
            continue;
        }
        if let Some(lib) = builtin_catalog::get(&imp.module) {
            let bindings: Vec<(&str, &str)> = if imp.glob {
                lib.symbols
                    .keys()
                    .map(|name| (name.as_str(), name.as_str()))
                    .collect()
            } else {
                imp.local_bindings()
                    .map(|(export, local, _)| (export, local))
                    .collect()
            };
            for (export, local) in bindings {
                if let Some(symbol) = lib.symbols.get(export) {
                    let mut item = aliased_symbol_completion(&imp.module, symbol, local);
                    describe_target_completion(&mut item, &imp.module, export, target);
                    push(&mut items, item, 2);
                }
            }
        }
    }
    for f in CSTD_FNS.iter() {
        push(
            &mut items,
            CompletionItem {
                label: f.name.clone(),
                kind: Some(CompletionItemKind::FUNCTION),
                detail: Some(f.signature.clone()),
                insert_text: Some(snippet_for_call(&f.name, &f.params)),
                insert_text_format: Some(InsertTextFormat::SNIPPET),
                documentation: Some(Documentation::MarkupContent(MarkupContent {
                    kind: MarkupKind::Markdown,
                    value: format!("From `cstd`.\n\n```mikasa\n{}\n```", f.signature),
                })),
                ..Default::default()
            },
            4,
        );
    }

    // Keyword completions come from the shared lexicon
    // (editors/mikasa-lexicon.json), the same source the hover cheatsheet
    // and the MUI/CRM extension use — so they can never drift.
    push(
        &mut items,
        CompletionItem {
            label: "println".into(),
            kind: Some(CompletionItemKind::FUNCTION),
            detail: Some("println(values...)".into()),
            insert_text: Some("println(${1:value})".into()),
            insert_text_format: Some(InsertTextFormat::SNIPPET),
            documentation: Some(Documentation::MarkupContent(MarkupContent {
                kind: MarkupKind::Markdown,
                value: "```mikasa\nprintln(values...)\n```\n\nPrints values followed by a newline."
                    .into(),
            })),
            ..Default::default()
        },
        3,
    );
    // Contextual keywords may share a spelling with a user function.
    for e in crate::lexicon::keywords() {
        items.push(CompletionItem {
            label: e.name.clone(),
            kind: Some(CompletionItemKind::KEYWORD),
            detail: Some(e.doc.clone()),
            sort_text: Some(format!("3{}", e.name)),
            tags: mikasa_syntax::ext::stdlib_deprecation(&e.name)
                .map(|_| vec![CompletionItemTag::DEPRECATED]),
            ..Default::default()
        });
    }

    for e in crate::lexicon::types() {
        push(
            &mut items,
            CompletionItem {
                label: e.name.clone(),
                kind: Some(CompletionItemKind::TYPE_PARAMETER),
                detail: Some(e.doc.clone()),
                ..Default::default()
            },
            3,
        );
    }
    for ty in ["void", "str"] {
        push(
            &mut items,
            CompletionItem {
                label: ty.into(),
                kind: Some(CompletionItemKind::TYPE_PARAMETER),
                detail: Some(format!("{ty} type")),
                ..Default::default()
            },
            3,
        );
    }

    for item in rust_prelude::all() {
        push(
            &mut items,
            CompletionItem {
                label: item.label.to_string(),
                kind: Some(item.kind),
                detail: Some(item.detail.to_string()),
                insert_text: Some(item.insert.to_string()),
                insert_text_format: Some(InsertTextFormat::SNIPPET),
                documentation: Some(Documentation::MarkupContent(MarkupContent {
                    kind: MarkupKind::Markdown,
                    value: item.doc.to_string(),
                })),
                ..Default::default()
            },
            5,
        );
    }

    let notes = doc.deprecated_notes.get_or_init(|| {
        mikasa_syntax::deprecated::visible_notes(doc.source(), importer.as_deref(), target)
    });
    for (name, note) in notes {
        if let Some(item) = items.iter_mut().find(|item| item.label == *name) {
            mark_deprecated_completion(item, note);
        } else {
            items.push(CompletionItem {
                label: name.clone(),
                kind: Some(CompletionItemKind::REFERENCE),
                tags: Some(vec![CompletionItemTag::DEPRECATED]),
                detail: Some(format!(
                    "Deprecated{}{}",
                    if note.is_empty() { "" } else { ": " },
                    note
                )),
                ..Default::default()
            });
        }
    }
    Ok(Some(items))
}

fn markdown_hover(value: String, range: Option<Range>) -> Hover {
    Hover {
        contents: HoverContents::Markup(MarkupContent {
            kind: MarkupKind::Markdown,
            value,
        }),
        range,
    }
}

fn known_library_import(imp: &imports::ImportRef, dir: Option<&Path>) -> bool {
    if builtin_catalog::get(&imp.module).is_none() {
        return false;
    }
    matches!(
        imports::resolve(&imp.module, dir),
        imports::Resolution::Stdlib | imports::Resolution::Cstd
    )
}

fn imported_symbol<'a>(
    doc: &'a Document,
    name: &str,
    dir: Option<&Path>,
) -> Option<(&'a str, &'static builtin_catalog::Symbol)> {
    for imp in doc.imports() {
        let Some(export) = (if imp.glob {
            Some(name)
        } else if imp.named {
            imp.export_for_local(name)
        } else {
            None
        }) else {
            continue;
        };
        if let Some(symbol) =
            builtin_catalog::get(&imp.module).and_then(|lib| lib.symbols.get(export))
        {
            if dir.is_some()
                && !matches!(
                    doc.resolution(&imp.module),
                    imports::Resolution::Stdlib | imports::Resolution::Cstd
                )
                || dir.is_none() && !known_library_import(imp, dir)
            {
                continue;
            }
            return Some((&imp.module, symbol));
        }
    }
    None
}

// Explicit LSP target preview; this does not change compiler invocation.
// Each accepted OS/family/arch matches ConfigTarget spellings.
fn editor_target(
    options: Option<&serde_json::Value>,
) -> std::result::Result<ConfigTarget<'static>, String> {
    let Some(value) = options.and_then(|v| v.get("mikasaTarget")) else {
        return Ok(ConfigTarget::host("rust"));
    };
    let host = ConfigTarget::host("rust");
    if !value.is_object() {
        return Err("mikasaTarget must be an object".into());
    }
    let field = |key: &str, default: &'static str, values: &'static [&'static str]| match value
        .get(key)
    {
        None => Ok(default),
        Some(v) => v
            .as_str()
            .and_then(|s| values.iter().copied().find(|&allowed| s == allowed))
            .ok_or_else(|| format!("invalid mikasaTarget.{key}; expected {}", values.join(", "))),
    };
    let os = field(
        "os",
        host.os,
        &[
            "windows", "macos", "ios", "android", "linux", "freebsd", "unknown",
        ],
    )?;
    let arch = field(
        "arch",
        host.arch,
        &[
            "x86", "x86_64", "aarch64", "arm", "riscv64", "wasm32", "wasm64",
        ],
    )?;
    let family = match os {
        "windows" => "windows",
        "unknown" if arch.starts_with("wasm") => "wasm",
        "unknown" => "unknown",
        _ if os == host.os => host.family,
        _ => "unix",
    };
    let backend = field("backend", host.backend, &["rust", "vm", "native", "jit"])?;
    Ok(ConfigTarget::new(os, arch, family, backend))
}

fn system_targets(module: &str, name: &str) -> Option<&'static [&'static str]> {
    (builtin_imports::bundled_module(module) == Some("native_system"))
        .then(|| system_export_targets(name))
        .flatten()
}

fn describe_target_completion(
    item: &mut CompletionItem,
    module: &str,
    export: &str,
    target: ConfigTarget<'_>,
) {
    let Some(targets) = system_targets(module, export) else {
        return;
    };
    describe_target_presence(item, targets, target);
}

fn describe_target_presence(item: &mut CompletionItem, targets: &[&str], target: ConfigTarget<'_>) {
    let supported = targets.contains(&target.os);
    let detail = item.detail.get_or_insert_with(String::new);
    detail.push_str(if supported {
        " — available on selected OS "
    } else {
        " — unsupported on selected OS "
    });
    detail.push_str(target.os);
    // Keep all exports visible so a user writing a guarded implementation for
    // another target can discover its APIs. Prioritize the selected OS.
    if !supported {
        item.sort_text = Some(format!("~{}", item.label));
    }
}

fn symbol_markdown(module: &str, symbol: &builtin_catalog::Symbol) -> String {
    static CACHE: Lazy<dashmap::DashMap<(String, String), String>> =
        Lazy::new(dashmap::DashMap::new);
    let key = (module.to_owned(), symbol.name.clone());
    if let Some(found) = CACHE.get(&key) {
        return found.clone();
    }
    let value = build_symbol_markdown(module, symbol);
    CACHE.insert(key, value.clone());
    value
}

fn build_symbol_markdown(module: &str, symbol: &builtin_catalog::Symbol) -> String {
    let lang = if symbol.rust { "rust" } else { "mikasa" };
    let targets_note = system_targets(module, &symbol.name).map_or(String::new(), |targets| format!(
        "\n\nSupported host OS: {}. Unsupported (-11) on others. Hosted native service; not an arbitrary platform syscall.",
        targets.join(", ")
    ));
    let declarations = library_info::index(module);
    let declaration = declarations.get(&symbol.name);
    let outline = library_info::type_outline(module, &symbol.name);
    let signature = outline.as_deref().unwrap_or(&symbol.signature);
    let mut out = format!("```{lang}\n{signature}\n```\n\n");
    let comment = declaration.and_then(|d| d.comment.as_deref());
    if let Some(note) = library_info::note(module, &symbol.name) {
        out.push_str(&note);
        out.push_str("\n\n");
    } else if let Some(comment) = comment {
        out.push_str(comment);
        out.push_str("\n\n");
    }
    let category = symbol
        .description
        .split_once(".\n\n")
        .filter(|(_, rest)| comment == Some(*rest))
        .map_or(symbol.description.as_str(), |(head, _)| head);
    out.push_str(&format!(
        "From `{module}`. {category}{targets_note}\n\n{}",
        library_info::reference(module)
    ));
    out
}

fn module_markdown(module: &str) -> String {
    let mut out = format!("**`{module}`**\n\n");
    if let Some(summary) = library_info::module_summary(module) {
        out.push_str(&summary);
        out.push_str("\n\n");
    }
    if let Some(lib) = builtin_catalog::get(module) {
        let mut names: Vec<&str> = lib.symbols.keys().map(String::as_str).collect();
        names.sort_by_key(|n| (!n.starts_with(char::is_uppercase), *n));
        if !names.is_empty() {
            let total = names.len();
            let listed: Vec<_> = names.iter().take(12).map(|n| format!("`{n}`")).collect();
            out.push_str(&format!("Exports: {}", listed.join(", ")));
            if total > 12 {
                out.push_str(&format!(" and {} more", total - 12));
            }
            out.push_str("\n\n");
        }
    }
    out.push_str(&library_info::reference(module));
    out
}

fn symbol_completion(module: &str, symbol: &builtin_catalog::Symbol, call: bool) -> CompletionItem {
    let insert_text = if call {
        symbol
            .params
            .as_ref()
            .map(|params| snippet_for_call(&symbol.name, params))
    } else {
        None
    };
    CompletionItem {
        label: symbol.name.clone(),
        kind: Some(if library_info::class_of(module, &symbol.name).is_some() {
            if symbol.signature.starts_with("class ") {
                CompletionItemKind::CLASS
            } else {
                CompletionItemKind::STRUCT
            }
        } else if !symbol.rust
            && symbol.params.is_none()
            && symbol.name.starts_with(char::is_uppercase)
            && library_info::index(module)
                .get(&symbol.name)
                .is_some_and(|d| matches!(d.kind, "struct" | "class"))
        {
            CompletionItemKind::STRUCT
        } else if symbol.params.is_some() || symbol.signature.starts_with("pub fn ") {
            CompletionItemKind::FUNCTION
        } else {
            CompletionItemKind::REFERENCE
        }),
        detail: Some(system_targets(module, &symbol.name).map_or_else(
            || symbol.signature.clone(),
            |targets| format!("{} — {}", symbol.signature, targets.join(", ")),
        )),
        documentation: Some(Documentation::MarkupContent(MarkupContent {
            kind: MarkupKind::Markdown,
            value: symbol_markdown(module, symbol),
        })),
        insert_text_format: insert_text.as_ref().map(|_| InsertTextFormat::SNIPPET),
        insert_text,
        ..Default::default()
    }
}

fn aliased_symbol_completion(
    module: &str,
    symbol: &builtin_catalog::Symbol,
    local: &str,
) -> CompletionItem {
    let mut item = symbol_completion(module, symbol, true);
    if local != symbol.name {
        item.label = local.to_owned();
        item.insert_text = symbol
            .params
            .as_ref()
            .map(|params| snippet_for_call(local, params));
        item.detail = Some(format!("{local} (alias of {})", symbol.signature));
    }
    item
}

fn wrapper_completions(doc: &Document, pos: Position) -> Option<Vec<CompletionItem>> {
    let byte = position_to_byte(&doc.text, pos)?;
    let text = doc.source();
    let at = text[..byte].rfind('@')?;
    let prefix = &text[at + 1..byte];
    if !prefix
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_')
        || text[..at]
            .rsplit('\n')
            .next()
            .is_some_and(|line| line.contains("//"))
    {
        return None;
    }
    let end = byte
        + text[byte..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .map(char::len_utf8)
            .sum::<usize>();
    let range = doc.span_to_range(Span::new(at as u32, end as u32));
    let mut items = Vec::new();
    if "deprecated".starts_with(prefix) {
        items.push(CompletionItem {
            label: "@deprecated".into(),
            kind: Some(CompletionItemKind::KEYWORD),
            detail: Some("Optional replacement message; warn at uses".into()),
            text_edit: Some(CompletionTextEdit::Edit(TextEdit {
                range,
                new_text: "@deprecated".into(),
            })),
            ..Default::default()
        });
    }
    if "propertyWrapper".starts_with(prefix) {
        items.push(CompletionItem {
            label: "@propertyWrapper".into(),
            kind: Some(CompletionItemKind::KEYWORD),
            detail: Some("Targets: field, struct, class".into()),
            text_edit: Some(CompletionTextEdit::Edit(TextEdit {
                range,
                new_text: "@propertyWrapper(field)".into(),
            })),
            ..Default::default()
        });
    }
    for w in mikasa_syntax::property_wrappers::wrapper_info(text)
        .into_iter()
        .filter(|w| w.name.starts_with(prefix))
    {
        let sig = format!("@{}({})", w.name, w.parameters.join(", "));
        items.push(CompletionItem {
            label: format!("@{}", w.name),
            kind: Some(CompletionItemKind::FUNCTION),
            detail: Some(format!("{sig} — targets: {}", w.targets.join(", "))),
            text_edit: Some(CompletionTextEdit::Edit(TextEdit {
                range,
                new_text: sig,
            })),
            ..Default::default()
        });
    }
    Some(items)
}

fn import_completions(
    doc: &Document,
    pos: Position,
    target: ConfigTarget<'_>,
    importer: Option<&Path>,
) -> Option<Vec<CompletionItem>> {
    let byte = position_to_byte(&doc.text, pos)?;
    let input = doc.source();
    let start = input[..byte].rfind('\n').map_or(0, |p| p + 1);
    let end = input[byte..].find('\n').map_or(input.len(), |p| byte + p);
    let line = &input[start..end];
    let before = &input[start..byte];
    // Names inside an existing list: offer only this module's declarations.
    for imp in doc.imports() {
        if let Some(list) = imp.list_span {
            if byte >= list.start as usize && byte <= list.end as usize {
                if let Some((module, same)) = importer
                    .filter(|path| {
                        matches!(
                            imports::resolve(&imp.module, path.parent()),
                            imports::Resolution::Local(_)
                        )
                    })
                    .and_then(|path| imports::local_module_visibility(&imp.module, path, target))
                {
                    let source = doc.local_module(&imp.module);
                    return Some(
                        module
                            .declarations
                            .iter()
                            .filter(|(name, _)| module.is_exported(name, same))
                            .map(|(name, decl)| {
                                if let Some(source) = source.as_deref() {
                                    if let Some(mut item) =
                                        declaration(&source.parsed().nodes, name).and_then(|node| {
                                            declaration_completion(source, node, name)
                                        })
                                    {
                                        item.insert_text = None;
                                        item.insert_text_format = None;
                                        return item;
                                    }
                                }
                                CompletionItem {
                                    label: name.clone(),
                                    kind: Some(CompletionItemKind::REFERENCE),
                                    detail: Some(
                                        match decl.visibility {
                                            mikasa_syntax::visibility::Visibility::Public => {
                                                "pub declaration"
                                            }
                                            mikasa_syntax::visibility::Visibility::Crate => {
                                                "pub(crate) declaration"
                                            }
                                            _ => "module declaration",
                                        }
                                        .into(),
                                    ),
                                    ..Default::default()
                                }
                            })
                            .collect(),
                    );
                }
                let lib = builtin_catalog::get(&imp.module)?;
                return Some(
                    lib.symbols
                        .values()
                        .map(|symbol| {
                            let mut item = symbol_completion(&imp.module, symbol, false);
                            describe_target_completion(
                                &mut item,
                                &imp.module,
                                &symbol.name,
                                target,
                            );
                            item
                        })
                        .collect(),
                );
            }
        }
    }
    if !line
        .trim_start()
        .strip_prefix("import")
        .is_some_and(|rest| rest.starts_with(char::is_whitespace) || rest.starts_with('{'))
        || before.contains("//")
    {
        return None;
    }

    // After "from", replace the entire typed module spelling rather than
    // appending @ twice. Match a standalone keyword to avoid names containing from.
    let from = before.match_indices("from").find_map(|(i, key)| {
        let boundary = |c: char| !c.is_alphanumeric() && c != '_';
        (before[..i].chars().next_back().is_some_and(boundary)
            && before[i + key.len()..].chars().next().is_none_or(boundary))
        .then_some(i + key.len())
    })?;
    let tail = &before[from..];
    let partial = tail.trim_start();
    if !partial
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '@')
    {
        return None;
    }
    let token_start = byte - partial.len();
    let token_end = byte
        + input[byte..end]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '@')
            .map(char::len_utf8)
            .sum::<usize>();
    let range = doc.span_to_range(Span::new(token_start as u32, token_end as u32));
    let prefix = partial.trim_start_matches('@');
    let mut items: Vec<CompletionItem> = builtin_imports::reserved_names()
        .filter(|name| name.trim_start_matches('@').starts_with(prefix))
        .map(|name| CompletionItem {
            label: name.clone(),
            kind: Some(CompletionItemKind::MODULE),
            detail: Some("Mikasa built-in library".into()),
            documentation: Some(Documentation::MarkupContent(MarkupContent {
                kind: MarkupKind::Markdown,
                value: library_info::module_summary(&name)
                    .unwrap_or_else(|| builtin_catalog::documentation(&name)),
            })),
            text_edit: Some(CompletionTextEdit::Edit(TextEdit {
                range,
                new_text: name,
            })),
            ..Default::default()
        })
        .collect();
    if !partial.starts_with('@') {
        if let Some(path) = importer {
            let siblings = path.parent().and_then(|d| std::fs::read_dir(d).ok());
            for entry in siblings.into_iter().flatten().flatten() {
                let file = entry.path();
                if file == path
                    || !file
                        .extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| mikasa_syntax::ext::SOURCE_EXTS.contains(&e))
                {
                    continue;
                }
                let Some(stem) = file.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                if stem.starts_with(prefix) && stem.chars().all(|c| c.is_alphanumeric() || c == '_')
                {
                    items.push(CompletionItem {
                        label: stem.into(),
                        kind: Some(CompletionItemKind::FILE),
                        detail: Some("Local module".into()),
                        sort_text: Some(format!("0{stem}")),
                        text_edit: Some(CompletionTextEdit::Edit(TextEdit {
                            range,
                            new_text: stem.into(),
                        })),
                        ..Default::default()
                    });
                }
            }
        }
    }
    Some(items)
}

fn word_at(rope: &ropey::Rope, pos: Position) -> Option<String> {
    let col = position_to_char(rope, pos)?;
    let line_start = rope.line_to_char(pos.line as usize);
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '@';
    let mut start = col;
    let mut before = rope.chars_at(col);
    while start > line_start && before.prev().is_some_and(is_word) {
        start -= 1;
    }
    let mut end = col;
    let mut after = rope.chars_at(col);
    while after.next().is_some_and(is_word) {
        end += 1;
    }
    if start == end {
        return None;
    }
    Some(rope.slice(start..end).to_string())
}

/// Walk backwards from `pos` looking for the unmatched `(` of the enclosing
/// call, then read the identifier just before it. Returns `(callee, comma_count)`
/// where `comma_count` is the active parameter index (commas at our paren
/// depth between `(` and the cursor).
fn call_context_at(rope: &ropey::Rope, pos: Position) -> Option<(String, u32)> {
    let mut chars = rope
        .chars_at(position_to_char(rope, pos)?)
        .reversed()
        .peekable();
    let mut depth: i32 = 0;
    let mut commas: u32 = 0;
    loop {
        let c = chars.next()?;
        match c {
            ')' | ']' | '}' => depth += 1,
            '(' => {
                if depth == 0 {
                    break;
                }
                depth -= 1;
            }
            '[' | '{' => {
                if depth == 0 {
                    return None;
                }
                depth -= 1;
            }
            ',' if depth == 0 => commas += 1,
            _ => {}
        }
    }

    // Read the callee identifier immediately before `(`. Macros like
    // `println!(` carry a trailing `!` we need to skip — the lookup in
    // signature_help tries both `name` and `name!` so the bare ident is
    // enough.
    while chars.peek().is_some_and(|c| c.is_whitespace()) {
        chars.next();
    }
    if chars.peek() == Some(&'!') {
        chars.next();
    }
    let mut word: Vec<_> = chars
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    if word.is_empty() {
        return None;
    }
    word.reverse();
    Some((word.into_iter().collect(), commas))
}

fn builtin_info(word: &str) -> Option<String> {
    // Keyword + primitive-type cheatsheet lives in the shared lexicon
    // (editors/mikasa-lexicon.json) so the text is identical to what the
    // MUI/CRM extension shows for the same words. Edit the JSON, not this fn.
    crate::lexicon::builtin_markdown(word)
}

// (Keyword completion items are now built from crate::lexicon, which reads the
// shared editors/mikasa-lexicon.json — see the completion handler above.)

fn format_param(p: &Param) -> String {
    match &p.type_name {
        Some(t) => format!("{}: {}", p.name, t),
        None => p.name.clone(),
    }
}

/// Unified parameter-label representation used by signature_help. Lets us
/// merge AST-derived params (cstd, file-local) with the static slice of
/// strings that Rust-prelude entries carry.
struct ParamLabel {
    text: String,
}

impl ParamLabel {
    fn from_param(p: &Param) -> Self {
        Self {
            text: format_param(p),
        }
    }
}

fn format_signature(name: &str, params: &[Param], return_type: Option<&str>) -> String {
    let parts = params
        .iter()
        .map(format_param)
        .collect::<Vec<_>>()
        .join(", ");
    match return_type {
        Some(rt) if !rt.is_empty() && rt != "void" => {
            format!("func {} {}({})", rt, name, parts)
        }
        _ => format!("func {}({})", name, parts),
    }
}

/// Build a snippet like `name(${1:a}, ${2:b})` — VSCode jumps between
/// placeholders with Tab.
fn snippet_for_call(name: &str, params: &[Param]) -> String {
    if params.is_empty() {
        return format!("{}()", name);
    }
    let inner = params
        .iter()
        .enumerate()
        .map(|(i, p)| format!("${{{}:{}}}", i + 1, p.name))
        .collect::<Vec<_>>()
        .join(", ");
    format!("{}({})", name, inner)
}

/// Receiver of a `.<cursor>` member-access expression. Either a plain
/// identifier (variable / `self`) or a static call (`Class::method(args)`),
/// which we resolve to its return type later.
enum Receiver {
    /// `self` or a variable name.
    Plain(String),
    /// `Type::method` — the call result's type comes from the method's
    /// return type (or `Type` itself when method == "new").
    StaticCall { ty: String, method: String },
}

/// Walk back from `pos` to find the receiver of a `.<cursor>` member
/// access. Handles:
///   * `var.|`               → `Plain("var")`
///   * `self.|`              → `Plain("self")`
///   * `Class::new(args).|`  → `StaticCall { ty: "Class", method: "new" }`
///   * `Class::other(...).|` → `StaticCall { ty: "Class", method: "other" }`
///
/// Chained instance calls (`a.b().c.|`) are not yet supported.
fn receiver_before_dot(rope: &ropey::Rope, pos: Position) -> Option<Receiver> {
    let line = rope.get_line(pos.line as usize)?;
    let line_str = line.to_string();
    let chars: Vec<char> = line_str.chars().collect();
    let col = position_to_char(rope, pos)? - rope.line_to_char(pos.line as usize);

    // Walk back over an in-progress identifier (the user may have typed a
    // few chars after the dot already).
    let mut i = col;
    while i > 0 && (chars[i - 1].is_alphanumeric() || chars[i - 1] == '_') {
        i -= 1;
    }
    if i == 0 || chars[i - 1] != '.' {
        return None;
    }
    let dot_pos = i - 1;

    // Case A: `)` immediately before the dot → call-result receiver. Walk
    // back to the matching `(`, then read the callee.
    if dot_pos > 0 && chars[dot_pos - 1] == ')' {
        let mut depth = 1i32;
        let mut k = dot_pos - 1;
        while k > 0 {
            k -= 1;
            match chars[k] {
                ')' => depth += 1,
                '(' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
        }
        if depth != 0 {
            return None;
        }
        // `k` now points at `(`. The callee is the identifier just before.
        let mut m = k;
        while m > 0 && (chars[m - 1].is_alphanumeric() || chars[m - 1] == '_') {
            m -= 1;
        }
        if m == k {
            return None;
        }
        let callee: String = chars[m..k].iter().collect();
        // If preceded by `::`, the part before is the type.
        if m >= 2 && chars[m - 1] == ':' && chars[m - 2] == ':' {
            let mut n = m - 2;
            while n > 0 && (chars[n - 1].is_alphanumeric() || chars[n - 1] == '_') {
                n -= 1;
            }
            if n < m - 2 {
                let ty: String = chars[n..m - 2].iter().collect();
                if ty.chars().next().map(|c| c.is_uppercase()).unwrap_or(false) {
                    return Some(Receiver::StaticCall { ty, method: callee });
                }
            }
        }
        // Plain `func(...)` — fall back to plain identifier so callers can
        // try return-type lookup.
        return Some(Receiver::Plain(callee));
    }

    // Case B: identifier immediately before the dot.
    let mut j = dot_pos;
    while j > 0 && (chars[j - 1].is_alphanumeric() || chars[j - 1] == '_') {
        j -= 1;
    }
    if j == dot_pos {
        return None;
    }
    Some(Receiver::Plain(chars[j..dot_pos].iter().collect()))
}

/// Walk back from `pos` looking for `<Type>::<cursor>`. Returns the type
/// name if the immediately-preceding chars are `::` and the word before
/// starts with an uppercase letter (the convention for class names).
fn receiver_before_colons(rope: &ropey::Rope, pos: Position) -> Option<String> {
    let line = rope.get_line(pos.line as usize)?;
    let line_str = line.to_string();
    let chars: Vec<char> = line_str.chars().collect();
    let col = position_to_char(rope, pos)? - rope.line_to_char(pos.line as usize);

    // Walk back over an in-progress identifier (the user may have started
    // typing `Greeting::ne`).
    let mut i = col;
    while i > 0 && (chars[i - 1].is_alphanumeric() || chars[i - 1] == '_') {
        i -= 1;
    }
    // Expect `::` immediately before.
    if i < 2 || chars[i - 1] != ':' || chars[i - 2] != ':' {
        return None;
    }
    let colons_pos = i - 2;
    let mut j = colons_pos;
    while j > 0 && (chars[j - 1].is_alphanumeric() || chars[j - 1] == '_') {
        j -= 1;
    }
    if j == colons_pos {
        return None;
    }
    let receiver: String = chars[j..colons_pos].iter().collect();
    // Only treat capitalized identifiers as type names — keeps `var::`
    // (which would be a Rust path, not a class) from spamming completions.
    if !receiver
        .chars()
        .next()
        .map(|c| c.is_uppercase())
        .unwrap_or(false)
    {
        return None;
    }
    Some(receiver)
}

/// Static members of `class_name`: `new` (synthesised from a Mikasa-style
/// constructor) plus methods that don't take `self` as their first param.
/// Returns `None` when no class with that name exists in the file.
/// Only imported, source-backed managed classes participate. Do not infer
/// Buffer/Document by name alone or offer their methods to an unknown type.
fn imported_managed_class<'a>(
    doc: &'a Document,
    ty: &str,
) -> Option<(&'a str, &'static builtin_catalog::ManagedClass)> {
    if doc
        .parsed()
        .nodes
        .iter()
        .any(|n| matches!(n, AstNode::Class {name,..} | AstNode::Struct {name,..} if name==ty))
    {
        return None;
    }
    for imp in doc.imports() {
        if !managed_import(doc, imp) {
            continue;
        }
        let Some(export) = (if imp.glob {
            Some(ty)
        } else if imp.named {
            imp.export_for_local(ty)
        } else {
            None
        }) else {
            continue;
        };
        if let Some(class) = library_info::class_of(&imp.module, export) {
            return Some((&imp.module, class));
        }
    }
    None
}

// A return type declared by an already-imported class is reachable
// transitively in the same library. This enables instance methods on a
// returned socket/response/snapshot without advertising unimported static
// constructors. Never infer unrelated classes by their spelling.
fn related_managed_class<'a>(
    doc: &'a Document,
    ty: &str,
) -> Option<(&'a str, &'static builtin_catalog::ManagedClass)> {
    if let Some(class) = imported_managed_class(doc, ty) {
        return Some(class);
    }
    if doc
        .parsed()
        .nodes
        .iter()
        .any(|node| matches!(node,AstNode::Class{name,..}|AstNode::Struct{name,..} if name==ty))
    {
        return None;
    }
    for imp in doc.imports() {
        if !imp.named && !imp.glob && imp.module.starts_with('@') {
            if let Some(target) = library_info::class_of(&imp.module, ty) {
                return Some((&imp.module, target));
            }
        }
        if !imp.named || !managed_import(doc, imp) {
            continue;
        }
        let Some(lib) = builtin_catalog::get(&imp.module) else {
            continue;
        };
        let Some(target) = library_info::class_of(&imp.module, ty) else {
            continue;
        };
        let mut pending = imp
            .local_bindings()
            .filter_map(|(export, local, _)| imported_managed_class(doc, local).map(|_| export))
            .collect::<Vec<_>>();
        let mut seen = std::collections::BTreeSet::new();
        while let Some(name) = pending.pop() {
            if !seen.insert(name) {
                continue;
            }
            if name == ty {
                return Some((&imp.module, target));
            }
            if let Some(class) = library_info::class_of(&imp.module, name) {
                pending.extend(
                    class
                        .methods
                        .values()
                        .filter_map(|method| method.return_type.as_deref())
                        .filter(|rt| {
                            lib.classes.contains_key(*rt)
                                || library_info::class_of(&imp.module, rt).is_some()
                        }),
                );
            }
        }
    }
    None
}

fn managed_system_targets(module: &str, ty: &str, method: &str) -> Option<&'static [&'static str]> {
    (builtin_imports::bundled_module(module) == Some("native_system"))
        .then(|| system_method_targets(ty, method))
        .flatten()
}

fn canonical_managed_type<'a>(
    module: &str,
    class: &builtin_catalog::ManagedClass,
    fallback: &'a str,
) -> &'a str {
    builtin_catalog::get(module)
        .and_then(|lib| {
            lib.classes
                .iter()
                .find_map(|(name, candidate)| {
                    std::ptr::eq(candidate, class).then_some(name.as_str())
                })
                .or_else(|| {
                    let name = library_info::class_name(module, class)?;
                    lib.symbols.get_key_value(&name).map(|(k, _)| k.as_str())
                })
        })
        .unwrap_or(fallback)
}

fn managed_method_markdown(
    module: &str,
    ty: &str,
    method: &builtin_catalog::ManagedMethod,
) -> String {
    let mut availability = String::new();
    if let Some(targets) = managed_system_targets(module, ty, &method.name) {
        availability = format!(
            "\n\nSupported host OS: {}. Returns {} on others.",
            targets.join(", "),
            system_method_unsupported(ty, &method.name)
        );
    } else if builtin_imports::bundled_module(module) == Some("native_system") {
        if let Some(id) = system_method_predicate(ty, &method.name) {
            availability = format!("\n\nAvailability predicate: true when the actual host ABI id is {id}. This method is callable on other supported hosts.");
        }
    }
    let note = library_info::method_note(module, ty, &method.name)
        .map(|n| format!("{n}\n\n"))
        .unwrap_or_default();
    format!(
        "```mikasa\n{}\n```\n\n{note}On `{ty}` from `{module}`.{availability}\n\n{}",
        method.signature,
        library_info::reference(module)
    )
}
fn managed_method_completion(
    module: &str,
    ty: &str,
    method: &builtin_catalog::ManagedMethod,
) -> CompletionItem {
    CompletionItem {
        label: method.name.clone(),
        kind: Some(if method.is_static {
            CompletionItemKind::FUNCTION
        } else {
            CompletionItemKind::METHOD
        }),
        detail: Some(method.signature.clone()),
        insert_text: Some(snippet_for_call(&method.name, &method.params)),
        insert_text_format: Some(InsertTextFormat::SNIPPET),
        documentation: Some(Documentation::MarkupContent(MarkupContent {
            kind: MarkupKind::Markdown,
            value: managed_method_markdown(module, ty, method),
        })),
        ..Default::default()
    }
}

fn managed_return_type(doc: &Document, ty: &str, method: &str) -> Option<String> {
    let (_, class) = imported_managed_class(doc, ty)?;
    let method = class.methods.get(method)?;
    if !method.is_static {
        return None;
    }
    let rt = method.return_type.as_deref()?;
    let rt = if rt == "Self" { ty } else { rt };
    related_managed_class(doc, rt)?;
    Some(rt.to_owned())
}

fn managed_type_annotation(doc: &Document, ty: &mikasa_syntax::expr::Type) -> Option<String> {
    use mikasa_syntax::expr::Type;
    if let Type::Named(name, args) = ty {
        if args.is_empty() && imported_managed_class(doc, name).is_some() {
            return Some(name.clone());
        }
    }
    None
}

fn managed_rhs_type(
    doc: &Document,
    expr: &mikasa_syntax::expr::Expr,
    bindings: &std::collections::BTreeMap<String, String>,
) -> Option<String> {
    use mikasa_syntax::expr::ExprKind;
    match &expr.kind {
        ExprKind::Ident(name) => bindings.get(name).cloned(),
        ExprKind::Call { callee, .. } => match &callee.kind {
            ExprKind::Path { segments } => {
                if let [ty, method] = segments.as_slice() {
                    managed_return_type(doc, ty, method)
                } else {
                    None
                }
            }
            ExprKind::Member {
                base,
                field,
                optional: false,
            } => {
                let ty = managed_rhs_type(doc, base, bindings)?;
                let (_, class) = related_managed_class(doc, &ty)?;
                let method = class.methods.get(field)?;
                if method.is_static {
                    return None;
                }
                let rt = method.return_type.as_deref()?;
                let rt = if rt == "Self" { ty.as_str() } else { rt };
                related_managed_class(doc, rt)?;
                Some(rt.to_owned())
            }
            _ => None,
        },
        _ => None,
    }
}

// Sequential bindings in the enclosing function (or top-level) only. The
// real parser handles bare auto-bindings and explicit native class types.
// Ambiguous nested/shadowed flow and arbitrary RHS expressions are left to the
// normal editor fallback rather than inventing managed methods.
fn managed_variable_type(doc: &Document, name: &str, pos: Position) -> Option<String> {
    use mikasa_syntax::{
        expr::{ExprKind, Stmt},
        program::Item,
    };
    if !has_managed_import(doc) {
        return None;
    }
    let byte = position_to_byte(&doc.text, pos)? as u32;
    if doc.cached_program().is_none() && doc.source().len() > 16 * 1024 {
        return None;
    }
    let program = doc.program();
    let bind = |stmt: &Stmt, bindings: &mut std::collections::BTreeMap<String, String>| {
        let binding = match stmt {
            Stmt::Let {
                name, ty, value, ..
            } => Some((
                name,
                if let Some(ty) = ty {
                    managed_type_annotation(doc, ty)
                } else {
                    value
                        .as_ref()
                        .and_then(|v| managed_rhs_type(doc, v, bindings))
                },
            )),
            Stmt::Expr(expr) => {
                if let ExprKind::Assign { target, op, value } = &expr.kind {
                    if let ExprKind::Ident(name) = &target.kind {
                        Some((
                            name,
                            if *op == mikasa_syntax::expr::AssignOp::Plain {
                                managed_rhs_type(doc, value, bindings)
                            } else {
                                None
                            },
                        ))
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
            _ => None,
        };
        if let Some((name, ty)) = binding {
            if let Some(ty) = ty {
                bindings.insert(name.clone(), ty);
            } else {
                bindings.remove(name);
            }
        }
    };
    for item in &program.items {
        if let Item::Function { params, body, .. } | Item::GenericFunction { params, body, .. } =
            item
        {
            if body.span.contains(byte) {
                let mut bindings: std::collections::BTreeMap<String, String> = params
                    .iter()
                    .filter_map(|p| {
                        Some((
                            p.name.clone(),
                            managed_type_annotation(doc, p.ty.as_ref()?)?,
                        ))
                    })
                    .collect();
                for stmt in &body.stmts {
                    let span = stmt.span();
                    if span.start >= byte {
                        break;
                    }
                    if span.contains(byte)
                        && matches!(
                            stmt,
                            Stmt::If { .. }
                                | Stmt::Loop { .. }
                                | Stmt::For { .. }
                                | Stmt::While { .. }
                                | Stmt::BlockStmt(_)
                        )
                    {
                        return None;
                    }
                    bind(stmt, &mut bindings);
                }
                return bindings.get(name).cloned();
            }
        }
    }
    let mut bindings = std::collections::BTreeMap::new();
    for item in &program.items {
        if let Item::Stmt(stmt) = item {
            if stmt.span().start >= byte {
                break;
            }
            bind(stmt, &mut bindings);
        }
    }
    bindings.get(name).cloned()
}
fn managed_receiver_type(doc: &Document, receiver: &Receiver, pos: Position) -> Option<String> {
    match receiver {
        Receiver::Plain(name) => managed_variable_type(doc, name, pos).or_else(|| {
            if !has_managed_import(doc) {
                return None;
            }
            let ty = locals_at(doc, pos)
                .into_iter()
                .find(|l| l.name == *name)?
                .ty?;
            let ty = locals::bare(&ty);
            related_managed_class(doc, ty).map(|_| ty.to_owned())
        }),
        Receiver::StaticCall { ty, method } => managed_return_type(doc, ty, method),
    }
}
fn managed_member_hover(doc: &Document, pos: Position, word: &str) -> Option<Hover> {
    let (ty, is_static) = if let Some(ty) = receiver_before_colons(&doc.text, pos) {
        (ty, true)
    } else {
        (
            managed_receiver_type(doc, &receiver_before_dot(&doc.text, pos)?, pos)?,
            false,
        )
    };
    let (module, class) = if is_static {
        imported_managed_class(doc, &ty)?
    } else {
        related_managed_class(doc, &ty)?
    };
    let method = class.methods.get(word)?;
    if method.is_static != is_static {
        return None;
    }
    Some(markdown_hover(
        managed_method_markdown(module, canonical_managed_type(module, class, &ty), method),
        None,
    ))
}

fn static_members_of(
    doc: &Document,
    class_name: &str,
    target: ConfigTarget<'_>,
) -> Option<Vec<CompletionItem>> {
    if let Some((module, class)) = imported_managed_class(doc, class_name) {
        let export = canonical_managed_type(module, class, class_name);
        return Some(
            class
                .methods
                .values()
                .filter(|method| method.is_static)
                .map(|method| {
                    let mut item = managed_method_completion(module, export, method);
                    if let Some(targets) = managed_system_targets(module, export, &method.name) {
                        if let Some(detail) = item.detail.as_mut() {
                            detail.push_str(" — ");
                            detail.push_str(&targets.join(", "));
                        }
                        describe_target_presence(&mut item, targets, target);
                    }
                    item
                })
                .collect(),
        );
    }
    let module = owner_module(doc, class_name);
    let Some(members) = module.as_deref().unwrap_or(doc).class_members(class_name) else {
        let known = plain_static_members(doc, class_name);
        return match (known, infer::static_completions(doc, class_name)) {
            (Some(mut known), Some(more)) => {
                for item in more {
                    if !known.iter().any(|k| k.label == item.label) {
                        known.push(item);
                    }
                }
                Some(known)
            }
            (known, more) => known.or(more),
        };
    };
    let doc = module.as_deref().unwrap_or(doc);

    let mut items = Vec::new();

    for m in members {
        match m {
            ClassMember::Constructor { params, .. } => {
                // The Mikasa class syntax `ClassName(args) { ... }` lowers
                // to `pub fn new(args) -> Self` — surface it as `new`.
                let inner = params
                    .iter()
                    .enumerate()
                    .map(|(i, p)| format!("${{{}:{}}}", i + 1, p.name))
                    .collect::<Vec<_>>()
                    .join(", ");
                items.push(CompletionItem {
                    label: "new".to_string(),
                    kind: Some(CompletionItemKind::CONSTRUCTOR),
                    detail: Some(format_method_signature("new", params, Some("Self"))),
                    insert_text: Some(format!("new({})", inner)),
                    insert_text_format: Some(InsertTextFormat::SNIPPET),
                    documentation: Some(Documentation::MarkupContent(MarkupContent {
                        kind: MarkupKind::Markdown,
                        value: format!("Constructor for `{class_name}`."),
                    })),
                    ..Default::default()
                });
            }
            ClassMember::Method {
                name,
                params,
                return_type,
                ..
            } => {
                // Static method: doesn't take `self` / `Self` as first param.
                let is_static = params
                    .first()
                    .map(|p| p.name != "self" && p.name != "Self")
                    .unwrap_or(true);
                if !is_static {
                    continue;
                }
                let inner = params
                    .iter()
                    .enumerate()
                    .map(|(i, p)| format!("${{{}:{}}}", i + 1, p.name))
                    .collect::<Vec<_>>()
                    .join(", ");
                items.push(CompletionItem {
                    label: name.clone(),
                    kind: Some(CompletionItemKind::FUNCTION),
                    detail: Some(format_method_signature(
                        name,
                        params,
                        return_type.as_deref(),
                    )),
                    insert_text: Some(format!("{}({})", name, inner)),
                    insert_text_format: Some(InsertTextFormat::SNIPPET),
                    ..Default::default()
                });
            }
            ClassMember::Field { .. } => {
                // Fields are instance state — only available off `obj.`,
                // never `Type::`.
            }
        }
    }

    for item in &mut items {
        let name = if item.label == "new" {
            "<constructor>"
        } else {
            &item.label
        };
        if let Some(note) = mikasa_syntax::deprecated::member_note(doc.source(), class_name, name) {
            mark_deprecated_completion(item, &note);
        }
    }
    Some(items)
}

fn mark_deprecated_completion(item: &mut CompletionItem, note: &str) {
    item.tags = Some(vec![CompletionItemTag::DEPRECATED]);
    let detail = item.detail.get_or_insert_with(String::new);
    if !detail.is_empty() {
        detail.push_str(" — ")
    }
    detail.push_str("Deprecated");
    if !note.is_empty() {
        detail.push_str(": ");
        detail.push_str(note);
    }
}

/// Resolve `receiver` to a class in this file and return its members as
/// completion items. Handles:
///   * `self`     — finds the enclosing class via cursor byte offset
///   * `varname` — finds the matching `let`/`mut` and infers the type from
///     the source text immediately after `=`
fn members_of(doc: &Document, receiver: &Receiver, pos: Position) -> Option<Vec<CompletionItem>> {
    if let Some(ty) = managed_receiver_type(doc, receiver, pos) {
        let (module, class) = related_managed_class(doc, &ty)?;
        let export = canonical_managed_type(module, class, &ty);
        let mut items: Vec<_> = class
            .methods
            .values()
            .filter(|method| !method.is_static)
            .map(|method| managed_method_completion(module, export, method))
            .collect();
        if builtin_imports::bundled_module(module) == Some("time") {
            items.extend(field_completions(doc, &ty));
        }
        return Some(items);
    }
    let resolved_type = match receiver {
        Receiver::Plain(name) if name == "self" => enclosing_class(doc, pos),
        Receiver::Plain(name) => receiver_type(doc, name, pos),
        Receiver::StaticCall { ty, method } => {
            // `Class::new(...).|` → an instance of `Class`.
            if method == "new" {
                Some(ty.clone())
            } else {
                // Static method call: look up its return type from the
                // class definition. Fall back to the type itself when
                // the return is `Self` / `void` / unknown.
                doc.parsed()
                    .nodes
                    .iter()
                    .find_map(|n| match n {
                        AstNode::Class { name, members, .. } if name == ty => {
                            members.iter().find_map(|m| match m {
                                ClassMember::Method {
                                    name: mname,
                                    return_type,
                                    ..
                                } if mname == method => {
                                    let rt = return_type.clone().unwrap_or_default();
                                    let bare = rt.split('<').next().unwrap_or("").trim();
                                    if bare == "Self" || bare.is_empty() || bare == "void" {
                                        Some(ty.clone())
                                    } else {
                                        Some(bare.to_string())
                                    }
                                }
                                _ => None,
                            })
                        }
                        _ => None,
                    })
                    .or_else(|| Some(ty.clone()))
            }
        }
    };

    // 1) Class defined in this file or an imported module → its members.
    if let Some(ref tn) = resolved_type {
        let owner = locals::bare(tn);
        let module = owner_module(doc, owner);
        let owner_doc = module.as_deref().unwrap_or(doc);
        if let Some(class_members) = owner_doc.class_members(owner) {
            return Some(
                class_members
                    .iter()
                    .filter_map(member_to_completion)
                    .map(|mut item| {
                        if let Some(note) = mikasa_syntax::deprecated::member_note(
                            owner_doc.source(),
                            owner,
                            &item.label,
                        ) {
                            mark_deprecated_completion(&mut item, &note);
                        }
                        item
                    })
                    .collect(),
            );
        }
        // 2) Known stdlib type → curated method table.
        let methods = std_methods(tn);
        if !methods.is_empty() {
            return Some(
                methods
                    .into_iter()
                    .map(|m| std_method_to_completion(m, Some(owner)))
                    .collect(),
            );
        }
        let fields = field_completions(doc, owner);
        if !fields.is_empty() {
            return Some(fields);
        }
    }

    // 3) Type unknown → union of common stdlib methods so the user at
    //    least sees something useful (better than zero suggestions).
    let union = stdlib_methods::union_methods();
    if union.is_empty() {
        None
    } else {
        Some(
            union
                .iter()
                .map(|m| std_method_to_completion(m, None))
                .collect(),
        )
    }
}

fn std_method_to_completion(
    m: &stdlib_methods::StdMethod,
    receiver: Option<&str>,
) -> CompletionItem {
    let signature = m.signature(receiver);
    CompletionItem {
        label: m.label.to_string(),
        kind: Some(stdlib_methods::to_completion_kind()),
        detail: Some(signature.clone()),
        insert_text: Some(m.insert.to_string()),
        insert_text_format: Some(InsertTextFormat::SNIPPET),
        documentation: Some(Documentation::MarkupContent(MarkupContent {
            kind: MarkupKind::Markdown,
            value: format!("```mikasa\n{signature}\n```\n\n{}", m.doc),
        })),
        ..Default::default()
    }
}

/// Hover for a bare identifier that resolves to a local binding —
/// function param, class field reachable through `self`, or `let`/`mut`
/// declaration. Returns `None` when nothing matches.
///
/// Reuses `infer_variable_type` so the type-inference rules stay in one
/// place (param → field → let RHS literal/call).
fn local_binding_hover(doc: &Document, pos: Position, word: &str) -> Option<Hover> {
    // Distinguish `mut x` from `let x` (purely cosmetic in the hover
    // header) by walking the parsed Let nodes for the latest matching
    // binding.
    let let_meta = doc.parsed().nodes.iter().rev().find_map(|n| match n {
        AstNode::Let { name, mutable, .. } if name == word => Some(*mutable),
        _ => None,
    });

    // Also detect "this is a function param" so we can label it as such
    // instead of pretending it's a let binding.
    let byte = position_to_byte(&doc.text, pos)? as u32;
    let param_label = doc.parsed().nodes.iter().find_map(|n| match n {
        AstNode::Function {
            params,
            body: Some(b),
            ..
        } if b.contains(byte) => params
            .iter()
            .find(|p| p.name == word)
            .map(|p| (p.name.clone(), p.type_name.clone())),
        _ => None,
    });

    let inferred = infer_variable_type(doc, word, pos);

    // Decide which label to show.
    let (header, ty_text) = if let Some((name, ty)) = param_label {
        (
            format!("(parameter) {}", name),
            ty.unwrap_or_else(|| "?".to_string()),
        )
    } else {
        let mutable = let_meta?;
        let kw = if mutable { "mut" } else { "let" };
        (
            format!("{} {}", kw, word),
            inferred.clone().unwrap_or_else(|| "?".to_string()),
        )
    };

    Some(Hover {
        contents: HoverContents::Markup(MarkupContent {
            kind: MarkupKind::Markdown,
            value: format!("```mikasa\n{}: {}\n```", header, ty_text),
        }),
        range: None,
    })
}

/// Render a hover bubble for `member_name` looked up in `members`. Returns
/// `None` if the member doesn't exist. Used by both the class-context
/// hover branch and the file-wide fallback.
fn hover_for_member(class_name: &str, members: &[ClassMember], member_name: &str) -> Option<Hover> {
    let m = members.iter().find(|m| m.name() == member_name)?;
    let value = match m {
        ClassMember::Field {
            name, type_name, ..
        } => format!(
            "```mikasa\n{}: {}\n```\n\nField on `{}`.",
            name,
            type_name.as_deref().unwrap_or("?"),
            class_name
        ),
        ClassMember::Method {
            name,
            params,
            return_type,
            ..
        } => format!(
            "```mikasa\n{}\n```\n\nMethod on `{}`.",
            format_method_signature(name, params, return_type.as_deref()),
            class_name
        ),
        ClassMember::Constructor { params, .. } => format!(
            "```mikasa\n{}\n```\n\nConstructor for `{}`.",
            format_method_signature(class_name, params, None),
            class_name
        ),
    };
    Some(Hover {
        contents: HoverContents::Markup(MarkupContent {
            kind: MarkupKind::Markdown,
            value,
        }),
        range: None,
    })
}

/// Detect whether the word at `pos` is a member access (`.word` or
/// `::word`) and return the receiver's resolved type — could be a
/// class declared in the file OR a stdlib type (`String`, `Vec`, ...).
/// The caller decides which member table to consult.
fn member_receiver_type(doc: &Document, pos: Position, _word: &str) -> Option<String> {
    let line = doc.text.get_line(pos.line as usize)?;
    let line_str = line.to_string();
    let chars: Vec<char> = line_str.chars().collect();
    let col = position_to_char(&doc.text, pos)? - doc.text.line_to_char(pos.line as usize);

    // Walk back over the word itself so the receiver detectors can run
    // from the boundary just before it.
    let mut start = col;
    while start > 0 && (chars[start - 1].is_alphanumeric() || chars[start - 1] == '_') {
        start -= 1;
    }
    let probe = Position {
        line: pos.line,
        character: chars[..start].iter().map(|c| c.len_utf16()).sum::<usize>() as u32,
    };

    if let Some(ty) = receiver_before_colons(&doc.text, probe) {
        return Some(ty);
    }
    if let Some(rx) = receiver_before_dot(&doc.text, probe) {
        return match rx {
            Receiver::Plain(name) if name == "self" => enclosing_class(doc, pos),
            Receiver::Plain(name) => receiver_type(doc, &name, probe),
            Receiver::StaticCall { ty, method } => managed_return_type(doc, &ty, &method)
                .or_else(|| locals::Types::method(&FileTypes(doc), &ty, &method))
                .or(Some(ty)),
        };
    }
    None
}

fn member_to_completion(m: &ClassMember) -> Option<CompletionItem> {
    match m {
        ClassMember::Field {
            name, type_name, ..
        } => Some(CompletionItem {
            label: name.clone(),
            kind: Some(CompletionItemKind::FIELD),
            detail: type_name.clone(),
            ..Default::default()
        }),
        ClassMember::Method {
            name,
            params,
            return_type,
            ..
        } => {
            // Skip the leading `self` from the snippet — `self` is implicit
            // when the user already typed `obj.`.
            let visible_params: Vec<&Param> = params
                .iter()
                .filter(|p| p.name != "self" && p.name != "Self")
                .collect();
            let inner = visible_params
                .iter()
                .enumerate()
                .map(|(i, p)| format!("${{{}:{}}}", i + 1, p.name))
                .collect::<Vec<_>>()
                .join(", ");
            Some(CompletionItem {
                label: name.clone(),
                kind: Some(CompletionItemKind::METHOD),
                detail: Some(format_method_signature(
                    name,
                    params,
                    return_type.as_deref(),
                )),
                insert_text: Some(format!("{}({})", name, inner)),
                insert_text_format: Some(InsertTextFormat::SNIPPET),
                ..Default::default()
            })
        }
        ClassMember::Constructor { .. } => None,
    }
}

fn format_method_signature(name: &str, params: &[Param], return_type: Option<&str>) -> String {
    let parts = params
        .iter()
        .map(format_param)
        .collect::<Vec<_>>()
        .join(", ");
    match return_type {
        Some(rt) if !rt.is_empty() && rt != "void" => {
            format!("func {} {}({})", rt, name, parts)
        }
        _ => format!("func {}({})", name, parts),
    }
}

/// Find the class whose body contains `pos` (in byte offsets). Used to
/// resolve `self` member access inside a method body.
fn enclosing_class(doc: &Document, pos: Position) -> Option<String> {
    let byte = position_to_byte(&doc.text, pos)?;
    doc.parsed().nodes.iter().find_map(|n| match n {
        AstNode::Class {
            name,
            body: Some(b),
            ..
        } if b.contains(byte as u32) => Some(name.clone()),
        _ => None,
    })
}

/// Best-effort variable-type inference. Looks at, in order:
///   1. Function parameters of the function whose body span contains
///      the cursor (handles `func void shout(msg: &str) { msg.| }`).
///   2. Class fields, when the cursor is inside a method body and the
///      name matches a field (handles `self.name.|` indirectly via the
///      `self.` path; this covers shorthand cases too).
///   3. The latest `let`/`mut` binding's annotation or RHS literal.
fn infer_variable_type(doc: &Document, name: &str, pos: Position) -> Option<String> {
    if let Some(local) = locals_at(doc, pos).into_iter().find(|l| l.name == name) {
        if local.ty.is_some() {
            return local.ty;
        }
    }
    legacy_variable_type(doc, name, pos)
}

fn legacy_variable_type(doc: &Document, name: &str, pos: Position) -> Option<String> {
    if let Some(ty) = infer_local_class_binding(doc, name, pos) {
        return Some(ty);
    }
    // Step 1: enclosing function param.
    if let Some(byte) = position_to_byte(&doc.text, pos) {
        let byte = byte as u32;
        if let Some(ty) = doc.parsed().nodes.iter().find_map(|n| match n {
            AstNode::Function {
                params,
                body: Some(b),
                ..
            } if b.contains(byte) => params.iter().find_map(|p| {
                if p.name == name {
                    p.type_name.clone()
                } else {
                    None
                }
            }),
            _ => None,
        }) {
            return Some(ty);
        }
        // Step 2: enclosing class field.
        if let Some(ty) = doc.parsed().nodes.iter().find_map(|n| match n {
            AstNode::Class {
                members,
                body: Some(b),
                ..
            } if b.contains(byte) => members.iter().find_map(|m| match m {
                ClassMember::Field {
                    name: fname,
                    type_name,
                    ..
                } if fname == name => type_name.clone(),
                ClassMember::Method {
                    name: mname,
                    params,
                    body: Some(mb),
                    ..
                } if mb.contains(byte) || mname == name => params
                    .iter()
                    .find_map(|p| (p.name == name).then(|| p.type_name.clone()).flatten()),
                _ => None,
            }),
            _ => None,
        }) {
            return Some(ty);
        }
    }

    // Step 3: latest `let`/`mut` binding for this name.
    let span = doc.parsed().nodes.iter().rev().find_map(|n| match n {
        AstNode::Let { name: n2, span, .. } if n2 == name => Some(*span),
        _ => None,
    })?;
    // Read source from just past the binding span and look for an `=`.
    let from = span.end as usize;
    let src = doc.source();
    let tail = src.get(from..)?;

    // Skip whitespace, optional `: Type` annotation, then `=`.
    let bytes = tail.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    // Optional type annotation: `: Foo`
    if i < bytes.len() && bytes[i] == b':' {
        i += 1;
        // Capture the annotation as the type — wins over RHS inference.
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut end = i;
        while end < bytes.len() {
            let c = bytes[end];
            if c == b'=' || c == b'\n' || c == b';' {
                break;
            }
            end += 1;
        }
        let ann = tail[i..end].trim().trim_end_matches('=').trim().to_string();
        if !ann.is_empty() {
            // Strip generics: `Foo<...>` → `Foo`.
            let bare = ann.split('<').next().unwrap_or(&ann).trim().to_string();
            return Some(bare);
        }
    }
    // Otherwise look at the RHS of `=`.
    while i < bytes.len() && bytes[i] != b'=' {
        i += 1;
    }
    if i >= bytes.len() {
        return None;
    }
    i += 1; // skip `=`
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if i >= bytes.len() {
        return None;
    }

    // Literal patterns first.
    let rhs = &tail[i..];
    if rhs.starts_with('"') {
        return Some("String".to_string());
    }
    if rhs.starts_with('\'') {
        return Some("char".to_string());
    }
    if rhs.starts_with("true") || rhs.starts_with("false") {
        return Some("bool".to_string());
    }
    if rhs.starts_with("vec!") || rhs.starts_with('[') {
        return Some("Vec".to_string());
    }
    if rhs.starts_with("Some(") || rhs.starts_with("None") {
        return Some("Option".to_string());
    }
    if rhs.starts_with("Ok(") || rhs.starts_with("Err(") {
        return Some("Result".to_string());
    }
    let first_byte = rhs.as_bytes()[0];
    if first_byte.is_ascii_digit() {
        let literal = rhs
            .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '_'))
            .next()
            .unwrap_or("");
        return Some(
            if literal.contains('.') {
                "float"
            } else {
                "int"
            }
            .to_string(),
        );
    }

    // Identifier start: could be `ClassName(...)`, `ClassName::new(...)`,
    // or a call to a known function (cstd / file-local) whose return type
    // we can look up.
    let mut end = i;
    while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
        end += 1;
    }
    if end == i {
        return None;
    }
    let ident = &tail[i..end];

    // Class constructor (Mikasa class syntax) or `ClassName::new(...)`:
    // if `ident` matches a class declared in this file, the receiver type
    // is that class.
    if doc
        .parsed()
        .nodes
        .iter()
        .any(|n| matches!(n, AstNode::Class { name, .. } if name == ident))
    {
        return Some(ident.to_string());
    }

    // cstd / file-local function call: lift its return type.
    let return_ty = doc.parsed().nodes.iter().find_map(|n| match n {
        AstNode::Function {
            name, return_type, ..
        } if name == ident => return_type.clone(),
        _ => None,
    });
    if let Some(rt) = return_ty {
        let bare = rt.split('<').next().unwrap_or(&rt).trim().to_string();
        if !bare.is_empty() && bare != "void" {
            return Some(bare);
        }
    }

    // RHS starts with a lowercase identifier that we can resolve as a
    // local — propagate ITS type. Covers `mut abs = x < 0 ? -x : x`,
    // where the type comes from `x`. Guarded against self-reference so
    // a typo like `mut x = x` doesn't recurse forever.
    if !ident
        .chars()
        .next()
        .map(|c| c.is_uppercase())
        .unwrap_or(false)
        && ident != name
    {
        if let Some(propagated) = legacy_variable_type(doc, ident, pos) {
            return Some(propagated);
        }
    }

    // Last fallback: capitalized identifier → assume it's a type ctor we
    // don't have full info on (e.g. external Rust type the user `use`d).
    if ident
        .chars()
        .next()
        .map(|c| c.is_uppercase())
        .unwrap_or(false)
    {
        Some(ident.to_string())
    } else {
        None
    }
}

// Parse the enclosing original function independently so inheritance's
// generated class bodies cannot shift the editor's source offsets.
fn infer_local_class_binding(doc: &Document, name: &str, pos: Position) -> Option<String> {
    use mikasa_syntax::{
        expr::{Expr, ExprKind, Stmt, Type},
        program::Item,
    };
    use std::collections::BTreeMap;
    let byte = position_to_byte(&doc.text, pos)? as u32;
    let span = doc.parsed().nodes.iter().find_map(|node| match node {
        AstNode::Function {
            span,
            body: Some(body),
            ..
        } if body.contains(byte) => Some(*span),
        _ => None,
    })?;
    let source = doc.source().get(span.start as usize..span.end as usize)?;
    let program = mikasa_syntax::program::parse_editor(source, ConfigTarget::host("rust"));
    let Item::Function { params, body, .. } = program.items.first()? else {
        return None;
    };
    let known = |ty: &str| doc.class_members(ty).is_some();
    let annotation = |ty: &Type| match ty {
        Type::Named(n, args) if args.is_empty() && known(n) => Some(n.clone()),
        _ => None,
    };
    fn rhs(doc: &Document, e: &Expr, bindings: &BTreeMap<String, String>) -> Option<String> {
        match &e.kind {
            ExprKind::Ident(n) => bindings.get(n).cloned(),
            ExprKind::StructLit { name, .. } if doc.class_members(name).is_some() => {
                Some(name.clone())
            }
            ExprKind::Call { callee, .. } => match &callee.kind {
                ExprKind::Path { segments } if segments.len() == 2 => {
                    let ty = &segments[0];
                    let method = &segments[1];
                    let members = doc.class_members(ty)?;
                    if method == "new" {
                        return Some(ty.clone());
                    }
                    members.iter().find_map(|m| match m {
                        ClassMember::Method {
                            name,
                            return_type: Some(rt),
                            ..
                        } if name == method => {
                            let rt = if rt == "Self" { ty } else { rt };
                            doc.class_members(rt).map(|_| rt.clone())
                        }
                        _ => None,
                    })
                }
                ExprKind::Member { base, field, .. } => {
                    let ty = rhs(doc, base, bindings)?;
                    doc.class_members(&ty)?.iter().find_map(|m| match m {
                        ClassMember::Method {
                            name,
                            return_type: Some(rt),
                            ..
                        } if name == field => {
                            let rt = if rt == "Self" { &ty } else { rt };
                            doc.class_members(rt).map(|_| rt.clone())
                        }
                        _ => None,
                    })
                }
                _ => None,
            },
            _ => None,
        }
    }
    let mut bindings = BTreeMap::new();
    for p in params {
        if let Some(ty) = p.ty.as_ref().and_then(annotation) {
            bindings.insert(p.name.clone(), ty);
        }
    }
    for stmt in &body.stmts {
        if stmt.span().start >= byte.saturating_sub(span.start) {
            break;
        }
        let binding = match stmt {
            Stmt::Let {
                name, ty, value, ..
            } => Some((
                name,
                ty.as_ref()
                    .and_then(annotation)
                    .or_else(|| value.as_ref().and_then(|e| rhs(doc, e, &bindings))),
            )),
            Stmt::Expr(e) => match &e.kind {
                ExprKind::Assign { target, value, .. } => match &target.kind {
                    ExprKind::Ident(name) => Some((name, rhs(doc, value, &bindings))),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        };
        if let Some((name, ty)) = binding {
            if let Some(ty) = ty {
                bindings.insert(name.clone(), ty);
            } else {
                bindings.remove(name);
            }
        }
    }
    bindings.remove(name)
}

/// Return types known to this document for local type inference.
struct FileTypes<'a>(&'a Document);

fn doc_dir(doc: &Document) -> Option<&Path> {
    doc.path.as_deref().and_then(Path::parent)
}

fn managed_import(doc: &Document, imp: &imports::ImportRef) -> bool {
    imp.module.starts_with('@')
        || (matches!(imp.module.as_str(), "fs" | "time" | "io" | "json")
            && matches!(
                doc.resolution(&imp.module),
                imports::Resolution::Stdlib | imports::Resolution::Cstd
            ))
}

fn has_managed_import(doc: &Document) -> bool {
    doc.imports().iter().any(|imp| {
        managed_import(doc, imp)
            && builtin_catalog::get(&imp.module).is_some_and(|lib| {
                let managed = |name: &str| {
                    name.starts_with(char::is_uppercase)
                        && library_info::class_of(&imp.module, name).is_some()
                };
                if imp.glob || (!imp.named && imp.module.starts_with('@')) {
                    lib.symbols.keys().any(|name| managed(name))
                } else {
                    imp.named && imp.local_bindings().any(|(e, _, _)| managed(e))
                }
            })
    })
}

impl locals::Types for FileTypes<'_> {
    fn function(&self, name: &str) -> Option<String> {
        let doc = self.0;
        if let Some(ty) = locals::declaration_type(&doc.parsed().nodes, name) {
            return Some(ty);
        }
        if let Some((module, symbol)) = imported_symbol(doc, name, doc_dir(doc)) {
            if symbol.rust {
                return symbol
                    .signature
                    .rsplit_once("->")
                    .map(|(_, rt)| rt.split(" where ").next().unwrap_or(rt).trim().to_owned());
            }
            let rt = library_info::index(module)
                .get(&symbol.name)?
                .return_type
                .clone()?;
            // Preserve the local alias of a returned library class.
            if rt == symbol.name {
                return Some(name.to_owned());
            }
            return doc
                .imports()
                .iter()
                .filter(|imp| imp.module == module)
                .flat_map(|imp| imp.local_bindings())
                .find(|(export, _, _)| *export == rt)
                .map(|(_, local, _)| local.to_owned())
                .or(Some(rt));
        }
        let (_, export, module) = local_import(doc, name)?;
        locals::declaration_type(&module.parsed().nodes, &export)
    }

    fn method(&self, owner: &str, method: &str) -> Option<String> {
        let doc = self.0;
        let resolve = |rt: &str| {
            if rt == "Self" {
                owner.to_owned()
            } else {
                rt.to_owned()
            }
        };
        if let Some((_, class)) = related_managed_class(doc, owner) {
            return class
                .methods
                .get(method)?
                .return_type
                .as_deref()
                .map(resolve);
        }
        let module = owner_module(doc, owner);
        if let Some(members) = module.as_deref().unwrap_or(doc).class_members(owner) {
            return members.iter().find_map(|m| match m {
                ClassMember::Method {
                    name, return_type, ..
                } if name == method => return_type.as_deref().map(resolve),
                _ => None,
            });
        }
        stdlib_methods::methods_for(owner)
            .iter()
            .find(|m| m.label == method)?
            .return_type(owner)
            .filter(|rt| rt != "T" && rt != "V")
    }

    fn field(&self, owner: &str, field: &str) -> Option<String> {
        fields_of(self.0, owner)
            .into_iter()
            .find(|f| f.name == field)?
            .type_name
    }

    fn is_type(&self, name: &str) -> bool {
        self.0.class_members(name).is_some()
    }
}

fn locals_at(doc: &Document, pos: Position) -> Vec<locals::Local> {
    let Some(byte) = position_to_byte(&doc.text, pos) else {
        return Vec::new();
    };
    let inferred = infer::locals_of(&infer::analyze(doc, byte));
    let mut found = parsed_locals_at(doc, pos);
    for local in inferred {
        match found.iter_mut().find(|l| l.name == local.name) {
            Some(existing) => {
                let shadows = local.name != "self"
                    && (local.span.start > existing.span.end
                        || local.span.end < existing.span.start);
                if shadows {
                    *existing = local;
                } else if let Some(ty) = local.ty {
                    let partial = ty.contains("<_,") || ty.contains("<_>") || ty.contains(", _>");
                    if existing.ty.is_none() || !partial {
                        existing.ty = Some(ty);
                    }
                }
            }
            None => found.push(local),
        }
    }
    found
}

fn parsed_locals_at(doc: &Document, pos: Position) -> Vec<locals::Local> {
    let Some(byte) = position_to_byte(&doc.text, pos) else {
        return Vec::new();
    };
    // Hovering a parameter in the function header.
    let header = doc.parsed().nodes.iter().find_map(|n| match n {
        AstNode::Function {
            span,
            body: Some(body),
            params,
            ..
        } if span.start <= byte as u32 && (byte as u32) < body.start => Some(params),
        _ => None,
    });
    if let Some(params) = header {
        let on_name = params.iter().any(|p| {
            doc.source()
                .get(p.span.start as usize..p.span.end as usize)
                .and_then(|t| t.find(&p.name))
                .is_some_and(|i| {
                    let start = p.span.start + i as u32;
                    start <= byte as u32 && byte as u32 <= start + p.name.len() as u32
                })
        });
        if on_name {
            return params
                .iter()
                .map(|p| locals::Local {
                    name: p.name.clone(),
                    ty: p.type_name.clone(),
                    span: p.span,
                    kind: locals::LocalKind::Parameter,
                })
                .collect();
        }
    }
    let types = FileTypes(doc);
    if doc.cached_program().is_none() && doc.source().len() > 16 * 1024 {
        if let Some((offset, program)) = doc.scoped_program(byte) {
            return locals::visible_in(&program, &types, offset, byte as u32);
        }
    }
    locals::visible(doc.program(), &types, byte as u32)
}

fn receiver_type(doc: &Document, name: &str, pos: Position) -> Option<String> {
    let byte = position_to_byte(&doc.text, pos)?;
    let before = doc.source()[..byte].trim_end_matches(|c: char| c.is_alphanumeric() || c == '_');
    if let Some(receiver) = before.strip_suffix('.') {
        if receiver.ends_with(')') {
            return locals::Types::function(&FileTypes(doc), name);
        }
        // `a.b.` — follow the field chain from its root.
        let chain: Vec<&str> = receiver
            .rsplit(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.'))
            .next()
            .unwrap_or(receiver)
            .split('.')
            .collect();
        if chain.len() > 1 && chain.iter().all(|c| !c.is_empty()) {
            let mut ty = if chain[0] == "self" {
                enclosing_class(doc, pos)?
            } else {
                infer_variable_type(doc, chain[0], pos)?
            };
            for field in &chain[1..] {
                ty = locals::Types::field(&FileTypes(doc), locals::bare(&ty), field)?;
            }
            return Some(ty);
        }
    }
    infer_variable_type(doc, name, pos)
}

fn local_hover(doc: &Document, pos: Position, local: &locals::Local) -> Hover {
    let ty = local
        .ty
        .clone()
        .or_else(|| legacy_variable_type(doc, &local.name, pos))
        .unwrap_or_else(|| "?".into());
    let header = match local.kind {
        locals::LocalKind::Parameter => format!("(parameter) {}", local.name),
        locals::LocalKind::Mutable => format!("mut {}", local.name),
        locals::LocalKind::Binding => local.name.clone(),
    };
    let mut value = format!("```mikasa\n{header}: {ty}\n```");
    let owner = locals::bare(&ty);
    if let Some((module, symbol)) = imported_symbol(doc, owner, doc_dir(doc)) {
        if let Some(note) = library_info::note(module, &symbol.name) {
            value.push_str(&format!("\n\n**{}** — {note}", symbol.name));
        }
    }
    markdown_hover(value, None)
}

fn declaration<'a>(nodes: &'a [AstNode], word: &str) -> Option<&'a AstNode> {
    nodes.iter().find(|n| match n {
        AstNode::Function { name, .. }
        | AstNode::Class { name, .. }
        | AstNode::Struct { name, .. } => name == word,
        _ => false,
    })
}

fn local_import<'a>(
    doc: &'a Document,
    word: &str,
) -> Option<(&'a imports::ImportRef, String, Arc<Document>)> {
    for imp in doc.imports() {
        if imp.module.starts_with('@') {
            continue;
        }
        if imp.named {
            if let Some((export, _, _)) = imp.local_bindings().find(|(_, l, _)| *l == word) {
                if let Some(module) = doc.local_module(&imp.module) {
                    return Some((imp, export.to_owned(), module));
                }
            }
        } else if imp.glob {
            if let Some(module) = doc.local_module(&imp.module) {
                if declaration(&module.parsed().nodes, word).is_some() {
                    return Some((imp, word.to_owned(), module));
                }
            }
        }
    }
    None
}

/// The imported local module that declares type `name`, if it is not
/// declared in this document.
fn owner_module(doc: &Document, name: &str) -> Option<Arc<Document>> {
    if declaration(&doc.parsed().nodes, name).is_some() || !name.starts_with(char::is_uppercase) {
        return None;
    }
    if let Some((_, export, module)) = local_import(doc, name) {
        if export == name {
            return Some(module);
        }
    }
    doc.imports().iter().find_map(|imp| {
        let module = doc.local_module(&imp.module)?;
        declaration(&module.parsed().nodes, name)
            .is_some()
            .then_some(module)
    })
}

fn function_header(doc: &Document, node: &AstNode) -> String {
    let AstNode::Function {
        name,
        params,
        return_type,
        body,
        span,
    } = node
    else {
        return node.label().to_owned();
    };
    let end = body.map_or(span.end, |b| b.start) as usize;
    let source = doc.source();
    let start = span.start as usize;
    let line = source[..start.min(source.len())]
        .rfind('\n')
        .map_or(0, |i| i + 1);
    let prefix = source.get(line..start).unwrap_or("").trim();
    let start = if matches!(prefix, "pub" | "pub(crate)" | "private") {
        line
    } else {
        start
    };
    source
        .get(start..end)
        .map(|s| s.trim().trim_end_matches('{').trim())
        .filter(|s| {
            s.contains(name.as_str()) && s.contains('(') && s.ends_with(')') && s.len() < 400
        })
        .map(str::to_owned)
        .unwrap_or_else(|| format_signature(name, params, return_type.as_deref()))
}

fn declaration_outline(doc: &Document, node: &AstNode) -> String {
    match node {
        AstNode::Function { .. } => function_header(doc, node),
        AstNode::Struct { name, fields, .. } => {
            let mut out = format!("struct {name} {{\n");
            for field in fields {
                out.push_str(&format!("    {}\n", format_param(field)));
            }
            out.push('}');
            out
        }
        AstNode::Class {
            name,
            is_interface,
            members,
            ..
        } => {
            let kind = if *is_interface { "interface" } else { "class" };
            let members = doc.class_members(name).unwrap_or(members);
            let mut out = format!("{kind} {name} {{\n");
            for member in members.iter().take(40) {
                let line = match member {
                    ClassMember::Field {
                        name, type_name, ..
                    } => format!("{name}: {}", type_name.as_deref().unwrap_or("?")),
                    ClassMember::Method {
                        name,
                        params,
                        return_type,
                        ..
                    } => format_method_signature(name, params, return_type.as_deref()),
                    ClassMember::Constructor { params, .. } => {
                        format_method_signature(node.label(), params, None)
                    }
                };
                out.push_str(&format!("    {line}\n"));
            }
            out.push('}');
            out
        }
        other => other.label().to_owned(),
    }
}

fn declaration_markdown(doc: &Document, node: &AstNode) -> String {
    let mut value = format!("```mikasa\n{}\n```", declaration_outline(doc, node));
    if let Some(comment) = doc.preceding_doc_comment(node.span()) {
        value.push_str("\n\n");
        value.push_str(&comment);
    }
    value
}

fn program_declaration(doc: &Document, word: &str) -> Option<Span> {
    use mikasa_syntax::program::Item;
    let source = doc.source();
    if doc.cached_program().is_none()
        && !["enum ", "trait ", "type "]
            .iter()
            .any(|kind| source.contains(&format!("{kind}{word}")))
    {
        return None;
    }
    doc.program().items.iter().find_map(|item| match item {
        Item::Enum { name, span, .. }
        | Item::Trait { name, span, .. }
        | Item::TypeAlias { name, span, .. }
            if name == word =>
        {
            Some(*span)
        }
        _ => None,
    })
}

fn program_declaration_markdown(doc: &Document, word: &str) -> Option<String> {
    let span = program_declaration(doc, word)?;
    let text = doc.source().get(span.start as usize..span.end as usize)?;
    let shown: String = text.chars().take(800).collect();
    let mut value = format!("```mikasa\n{shown}\n```");
    if let Some(comment) = doc.preceding_doc_comment(span) {
        value.push_str("\n\n");
        value.push_str(&comment);
    }
    Some(value)
}

fn declaration_completion(doc: &Document, node: &AstNode, label: &str) -> Option<CompletionItem> {
    let documentation = || {
        Some(Documentation::MarkupContent(MarkupContent {
            kind: MarkupKind::Markdown,
            value: declaration_markdown(doc, node),
        }))
    };
    Some(match node {
        AstNode::Function {
            name,
            params,
            return_type,
            ..
        } => CompletionItem {
            label: label.to_owned(),
            kind: Some(CompletionItemKind::FUNCTION),
            detail: Some(format_signature(name, params, return_type.as_deref())),
            insert_text: Some(snippet_for_call(label, params)),
            insert_text_format: Some(InsertTextFormat::SNIPPET),
            documentation: documentation(),
            ..Default::default()
        },
        AstNode::Struct { name, .. } => CompletionItem {
            label: label.to_owned(),
            kind: Some(CompletionItemKind::STRUCT),
            detail: Some(format!("struct {name}")),
            documentation: documentation(),
            ..Default::default()
        },
        AstNode::Class {
            name, is_interface, ..
        } => CompletionItem {
            label: label.to_owned(),
            kind: Some(if *is_interface {
                CompletionItemKind::INTERFACE
            } else {
                CompletionItemKind::CLASS
            }),
            detail: Some(format!(
                "{} {name}",
                if *is_interface { "interface" } else { "class" }
            )),
            documentation: documentation(),
            ..Default::default()
        },
        _ => return None,
    })
}

fn fields_of(doc: &Document, owner: &str) -> Vec<Param> {
    let module = owner_module(doc, owner);
    let owner_doc = module.as_deref().unwrap_or(doc);
    if let Some(members) = owner_doc.class_members(owner) {
        return members
            .iter()
            .filter_map(|m| match m {
                ClassMember::Field {
                    name,
                    type_name,
                    span,
                } => Some(Param {
                    name: name.clone(),
                    type_name: type_name.clone(),
                    span: *span,
                }),
                _ => None,
            })
            .collect();
    }
    if let Some(AstNode::Struct { fields, .. }) = declaration(&owner_doc.parsed().nodes, owner) {
        return fields.clone();
    }
    let library = imported_symbol(doc, owner, doc_dir(doc))
        .map(|(module, symbol)| (module, symbol.name.as_str()))
        .or_else(|| {
            let (module, class) = related_managed_class(doc, owner)?;
            Some((module, canonical_managed_type(module, class, owner)))
        });
    library
        .and_then(|(module, name)| {
            library_info::index(module).get(name).map(|d| {
                library_info::public_fields(module, d)
                    .into_iter()
                    .cloned()
                    .collect()
            })
        })
        .unwrap_or_default()
}

fn field_completions(doc: &Document, owner: &str) -> Vec<CompletionItem> {
    fields_of(doc, owner)
        .into_iter()
        .map(|f| CompletionItem {
            detail: f.type_name,
            label: f.name,
            kind: Some(CompletionItemKind::FIELD),
            ..Default::default()
        })
        .collect()
}

fn std_methods(ty: &str) -> Vec<&'static stdlib_methods::StdMethod> {
    let mut methods: Vec<_> = stdlib_methods::methods_for(ty).iter().collect();
    // A `Map<K,V>` alias of `Vec<(K,V)>` also carries the map helpers.
    if locals::bare(ty) == "Vec" && ty.contains("<(") {
        for m in stdlib_methods::methods_for("Map") {
            if !methods.iter().any(|x| x.label == m.label) {
                methods.push(m);
            }
        }
    }
    methods
}

/// Associative members of enums and common built-in types.
fn plain_static_members(doc: &Document, ty: &str) -> Option<Vec<CompletionItem>> {
    use mikasa_syntax::program::Item;
    let modules = doc
        .imports()
        .iter()
        .filter_map(|imp| doc.local_module(&imp.module))
        .collect::<Vec<_>>();
    for source in std::iter::once(doc).chain(modules.iter().map(|m| m.as_ref())) {
        let found = source.program().items.iter().find_map(|item| match item {
            Item::Enum { name, variants, .. } if name == ty => Some(variants.clone()),
            _ => None,
        });
        if let Some(variants) = found {
            return Some(
                variants
                    .iter()
                    .map(|variant| {
                        let variant = variant.trim();
                        let label = variant
                            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                            .next()
                            .unwrap_or(variant);
                        CompletionItem {
                            label: label.into(),
                            kind: Some(CompletionItemKind::ENUM_MEMBER),
                            detail: Some(format!("{ty}::{variant}")),
                            ..Default::default()
                        }
                    })
                    .collect(),
            );
        }
    }
    let members: &[(&str, &str, &str)] = match ty {
        "Vec" => &[
            ("new", "new()", "Vec new()"),
            (
                "with_capacity",
                "with_capacity(${1:capacity})",
                "Vec with_capacity(capacity: int)",
            ),
        ],
        "String" => &[
            ("new", "new()", "String new()"),
            ("from", "from(${1:text})", "String from(text: &str)"),
        ],
        "Option" => &[
            ("Some", "Some(${1:value})", "Option<T> Some(value: T)"),
            ("None", "None", "Option<T> None"),
        ],
        "Result" => &[
            ("Ok", "Ok(${1:value})", "Result<T, E> Ok(value: T)"),
            ("Err", "Err(${1:error})", "Result<T, E> Err(error: E)"),
        ],
        "HashMap" => &[("new", "new()", "HashMap new()")],
        "HashSet" => &[("new", "new()", "HashSet new()")],
        _ => return None,
    };
    Some(
        members
            .iter()
            .map(|(label, insert, detail)| CompletionItem {
                label: (*label).into(),
                kind: Some(CompletionItemKind::FUNCTION),
                detail: Some((*detail).into()),
                insert_text: Some((*insert).into()),
                insert_text_format: Some(InsertTextFormat::SNIPPET),
                ..Default::default()
            })
            .collect(),
    )
}

fn is_member_access(rope: &ropey::Rope, pos: Position) -> bool {
    receiver_before_dot(rope, pos).is_some() || receiver_before_colons(rope, pos).is_some()
}

fn in_comment_or_string(doc: &Document, pos: Position) -> bool {
    use mikasa_syntax::tokenizer::kind::TokenKind as K;
    let Some(byte) = position_to_byte(&doc.text, pos) else {
        return false;
    };
    let tokens = doc.lexemes();
    let index = tokens.partition_point(|(_, span)| span.start < byte);
    tokens[..index]
        .last()
        .is_some_and(|(token, span)| match token.kind {
            K::Comment | K::DocComment => byte <= span.end,
            K::String => byte < span.end,
            _ => false,
        })
}

/// Position of the callee of the call around `pos` and whether it is a
/// static (`::`) access. `None` for plain calls.
fn callee_position(doc: &Document, pos: Position) -> Option<(Position, bool)> {
    let source = doc.source();
    let mut at = position_to_byte(&doc.text, pos)?;
    let mut depth = 0i32;
    loop {
        let c = source[..at].chars().next_back()?;
        at -= c.len_utf8();
        match c {
            ')' | ']' | '}' => depth += 1,
            '(' if depth == 0 => break,
            '(' | '[' | '{' => {
                if depth == 0 {
                    return None;
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    let head = source[..at].trim_end().trim_end_matches('!');
    let end = head.len();
    let start = head
        .trim_end_matches(|c: char| c.is_alphanumeric() || c == '_')
        .len();
    if start == end {
        return None;
    }
    let prefix = &source[..start];
    let position = doc.byte_to_position_pub(end);
    if prefix.ends_with("::") {
        Some((position, true))
    } else if prefix.ends_with('.') {
        Some((position, false))
    } else {
        None
    }
}

fn location(doc: &Document, uri: &Url, span: Span, name: &str) -> Location {
    // Narrow wide declaration spans to the declared name on its first line.
    let span = doc
        .source()
        .get(span.start as usize..span.end as usize)
        .and_then(|text| {
            let line = text.lines().next()?;
            let at = line.match_indices(name).find_map(|(i, _)| {
                let ident = |c: char| c.is_alphanumeric() || c == '_';
                let before = line[..i].chars().next_back().is_some_and(ident);
                let after = line[i + name.len()..].chars().next().is_some_and(ident);
                (!before && !after).then_some(i)
            })?;
            let start = span.start + at as u32;
            Some(Span::new(start, start + name.len() as u32))
        })
        .unwrap_or(span);
    Location {
        uri: uri.clone(),
        range: doc.span_to_range(span),
    }
}

fn document_uri(doc: &Document) -> Option<Url> {
    Url::from_file_path(doc.path.as_deref()?).ok()
}

fn library_location(module: &str, name: &str, member: Option<&str>) -> Option<Location> {
    let declarations = library_info::index(module);
    let decl = declarations.get(name)?;
    let path = library_info::cached_source(&decl.file)?;
    let uri = Url::from_file_path(path).ok()?;
    let source = Document::new(decl.code.to_owned(), 0);
    if let Some(member) = member {
        let body = decl
            .code
            .get(decl.span.start as usize..decl.span.end as usize)?;
        if let Some(at) = body.find(&format!("{member}(")) {
            let start = decl.span.start + at as u32;
            return Some(location(
                &source,
                &uri,
                Span::new(start, start + member.len() as u32),
                member,
            ));
        }
    }
    Some(location(&source, &uri, decl.span, name))
}

fn member_location(doc: &Document, uri: &Url, owner: &str, word: &str) -> Option<Location> {
    if let Some(members) = doc.class_members(owner) {
        let span = members.iter().find_map(|m| match m {
            ClassMember::Constructor { span, .. } if word == "new" => Some(*span),
            ClassMember::Field { name, span, .. } | ClassMember::Method { name, span, .. }
                if name == word =>
            {
                Some(*span)
            }
            _ => None,
        })?;
        return Some(location(doc, uri, span, word));
    }
    if let Some(AstNode::Struct { fields, .. }) = declaration(&doc.parsed().nodes, owner) {
        let field = fields.iter().find(|f| f.name == word)?;
        return Some(location(doc, uri, field.span, word));
    }
    None
}

fn definition(doc: &Document, uri: &Url, pos: Position, word: &str) -> Option<Location> {
    let byte = position_to_byte(&doc.text, pos)? as u32;
    for imp in doc.imports() {
        if !imp.module_span.contains(byte) {
            continue;
        }
        if let Some(module) = doc.local_module(&imp.module) {
            return Some(Location {
                uri: document_uri(&module)?,
                range: Range::default(),
            });
        }
        let file = builtin_catalog::sources(&imp.module).into_iter().next()?;
        return Some(Location {
            uri: Url::from_file_path(library_info::cached_source(&file)?).ok()?,
            range: Range::default(),
        });
    }
    if infer::is_access(doc, byte as usize) {
        if let Some(found) = infer::definition_at(doc, uri, byte as usize, word) {
            return Some(found);
        }
    }
    if is_member_access(&doc.text, pos) {
        let owner = if let Some(ty) = receiver_before_colons(&doc.text, pos) {
            ty
        } else {
            let receiver = receiver_before_dot(&doc.text, pos)?;
            managed_receiver_type(doc, &receiver, pos)
                .or_else(|| member_receiver_type(doc, pos, word))?
        };
        let owner = locals::bare(&owner);
        if let Some(found) = member_location(doc, uri, owner, word) {
            return Some(found);
        }
        if let Some(module) = owner_module(doc, owner) {
            return member_location(&module, &document_uri(&module)?, owner, word);
        }
        let (module, class) =
            imported_managed_class(doc, owner).or_else(|| related_managed_class(doc, owner))?;
        return library_location(
            module,
            canonical_managed_type(module, class, owner),
            Some(word),
        );
    }
    let in_import = doc
        .imports()
        .iter()
        .any(|imp| imp.list_span.is_some_and(|l| l.contains(byte)));
    if !in_import {
        if let Some(local) = locals_at(doc, pos).into_iter().find(|l| l.name == word) {
            if word == "self" {
                let class = local.ty?;
                let node = declaration(&doc.parsed().nodes, &class)?;
                return Some(location(doc, uri, node.span(), &class));
            }
            return Some(location(doc, uri, local.span, word));
        }
        if let Some(node) = declaration(&doc.parsed().nodes, word) {
            return Some(location(doc, uri, node.span(), word));
        }
        if let Some(span) = program_declaration(doc, word) {
            return Some(location(doc, uri, span, word));
        }
    }
    if let Some((_, export, module)) = local_import(doc, word) {
        let node = declaration(&module.parsed().nodes, &export)?;
        return Some(location(
            &module,
            &document_uri(&module)?,
            node.span(),
            &export,
        ));
    }
    if let Some((module, symbol)) = imported_symbol(doc, word, doc_dir(doc)) {
        return library_location(module, &symbol.name, None);
    }
    doc.parsed().nodes.iter().find_map(|node| match node {
        AstNode::Let { name, span, .. } if name == word => Some(location(doc, uri, *span, word)),
        _ => None,
    })
}

fn position_to_byte(rope: &ropey::Rope, pos: Position) -> Option<usize> {
    Some(rope.char_to_byte(position_to_char(rope, pos)?))
}

/// Cached cstd function table — name + params + pretty signature. Built
/// once at startup by parsing the embedded `cstd.crs` source.
struct CstdFn {
    name: String,
    params: Vec<Param>,
    signature: String,
}

const CSTD_SOURCE: &str = include_str!("../../../std/cstd.mika");

/// Brace-delimited ranges the editor can fold. A `defer` or `guard` block
/// folds like any other block — the tokenizer already knows where each brace
/// opens and closes.
fn folding_ranges(doc: &Document) -> Vec<FoldingRange> {
    let mut stack: Vec<u32> = Vec::new();
    let mut ranges = Vec::new();
    for (token, range) in doc.lexemes() {
        match token.kind {
            mikasa_syntax::tokenizer::kind::TokenKind::BraceStart => {
                stack.push(doc.text.byte_to_line(range.start.min(doc.text.len_bytes())) as u32);
            }
            mikasa_syntax::tokenizer::kind::TokenKind::BraceEnd => {
                let line = doc.text.byte_to_line(range.start.min(doc.text.len_bytes())) as u32;
                if let Some(start) = stack.pop() {
                    if line > start {
                        ranges.push(FoldingRange {
                            start_line: start,
                            start_character: None,
                            end_line: line,
                            end_character: None,
                            kind: Some(FoldingRangeKind::Region),
                            collapsed_text: None,
                        });
                    }
                }
            }
            _ => {}
        }
    }
    ranges
}

/// Re-indent on braces and trim trailing whitespace. Conservative on purpose:
/// it never rewrites a token, so a formatted file parses the same as before.
fn format_source(text: &str) -> String {
    let mut out = String::new();
    let mut indent: usize = 0;
    for raw in text.split_inclusive('\n') {
        let line = raw.trim_end_matches(['\n', '\r']);
        let trimmed = line.trim();
        if trimmed.starts_with('}') || trimmed.starts_with(']') || trimmed.starts_with(')') {
            indent = indent.saturating_sub(1);
        }
        if !trimmed.is_empty() {
            for _ in 0..indent {
                out.push_str("    ");
            }
            out.push_str(trimmed);
        }
        if raw.ends_with('\n') {
            out.push('\n');
        }
        let opens = trimmed.matches('{').count() + trimmed.matches('[').count();
        let closes = trimmed.matches('}').count() + trimmed.matches(']').count();
        if opens > closes {
            indent += opens - closes;
        }
    }
    out
}

/// Semantic token type indexes — must match the legend advertised in
/// `initialize`.
const ST_KEYWORD: u32 = 0;
const ST_FUNCTION: u32 = 1;
const ST_TYPE: u32 = 2;
const ST_VARIABLE: u32 = 3;
const ST_NUMBER: u32 = 4;
const ST_STRING: u32 = 5;
const ST_COMMENT: u32 = 6;
const ST_OPERATOR: u32 = 7;
const ST_MACRO: u32 = 8;

fn contract_introducer(value: &str) -> bool {
    matches!(value, "requires" | "ensures" | "ghost" | "invariant")
}

fn next_significant(
    tokens: &[(
        mikasa_syntax::tokenizer::tokens::Token,
        std::ops::Range<usize>,
    )],
    index: usize,
) -> Option<&mikasa_syntax::tokenizer::tokens::Token> {
    tokens.iter().skip(index + 1).find_map(|(next, _)| {
        (!matches!(
            next.kind,
            mikasa_syntax::tokenizer::kind::TokenKind::Whitespace
                | mikasa_syntax::tokenizer::kind::TokenKind::Newline
                | mikasa_syntax::tokenizer::kind::TokenKind::Comment
                | mikasa_syntax::tokenizer::kind::TokenKind::DocComment
        ))
        .then_some(next)
    })
}

fn contract_token_at(
    tokens: &[(
        mikasa_syntax::tokenizer::tokens::Token,
        std::ops::Range<usize>,
    )],
    byte: usize,
    word: &str,
) -> bool {
    let Some(index) = tokens
        .iter()
        .position(|(token, span)| byte >= span.start && byte <= span.end && token.value == word)
    else {
        return false;
    };
    let Some(next) = next_significant(tokens, index) else {
        return false;
    };
    if word == "old" {
        matches!(
            next.kind,
            mikasa_syntax::tokenizer::kind::TokenKind::ParenthesesStart
                | mikasa_syntax::tokenizer::kind::TokenKind::ParametersStart
        )
    } else {
        contract_introducer(word)
            && next.kind == mikasa_syntax::tokenizer::kind::TokenKind::BraceStart
    }
}

fn token_type(kind: &mikasa_syntax::tokenizer::kind::TokenKind, value: &str) -> Option<u32> {
    use mikasa_syntax::tokenizer::kind::TokenKind::*;
    Some(match kind {
        Keyword | For | Loop | While | Break | Continue | In | Yield | From | Import | As
        | Public | Own => ST_KEYWORD,
        Number => ST_NUMBER,
        String | InterpolatedString => ST_STRING,
        Comment | DocComment => ST_COMMENT,
        Operator | OptionalChain => ST_OPERATOR,
        Identifier if value.ends_with('!') => ST_MACRO,
        Identifier if value.chars().next().is_some_and(|c| c.is_ascii_uppercase()) => ST_TYPE,
        Identifier => ST_VARIABLE,
        ReturnType => ST_TYPE,
        _ => return None,
    })
}

/// Encode the token stream as LSP semantic tokens (delta-encoded).
fn semantic_tokens(doc: &Document) -> Vec<SemanticToken> {
    let tokens = doc.lexemes();
    let mut out = Vec::new();
    let mut prev_line: u32 = 0;
    let mut prev_col: u32 = 0;
    let mut bytes = 0;
    let mut pos = Position::new(0, 0);
    let source = doc.source();
    let mut skip_lf = false;
    let mut advance = |stop: usize| {
        // Lexeme offsets are in original source. Walk each UTF-8 byte once,
        // including whitespace, rather than looking up every prefix in Rope.
        let segment = source.get(bytes..stop)?;
        if segment.is_ascii()
            && !segment.as_bytes().contains(&b'\n')
            && !segment.as_bytes().contains(&b'\r')
        {
            pos.character += segment.len() as u32;
            if !segment.is_empty() {
                skip_lf = false;
            }
        } else {
            for c in segment.chars() {
                if c == '\r' {
                    pos.line += 1;
                    pos.character = 0;
                    skip_lf = true;
                } else if c == '\n' {
                    if !skip_lf {
                        pos.line += 1;
                    }
                    pos.character = 0;
                    skip_lf = false;
                } else {
                    pos.character += c.len_utf16() as u32;
                    skip_lf = false;
                }
            }
        }
        bytes = stop;
        Some(pos)
    };
    for (i, (token, range)) in tokens.iter().enumerate() {
        let Some(mut ty) = token_type(&token.kind, &token.value) else {
            continue;
        };
        if range.is_empty() {
            continue;
        }
        let Some(start) = advance(range.start) else {
            continue;
        };
        let Some(end) = advance(range.end) else {
            continue;
        };
        let (line, col, end_line, end_col) = (start.line, start.character, end.line, end.character);
        if line != end_line || end_col <= col {
            continue;
        }
        // private is contextual in the parser (not a globally reserved
        // identifier). Only mark it as a keyword before a declaration.
        if token.value == "private"
            && ty == ST_VARIABLE
            && next_significant(tokens, i).is_some_and(|next| {
                matches!(
                    next.value.as_str(),
                    "func" | "async" | "unsafe" | "type" | "struct" | "class" | "enum" | "trait"
                )
            })
        {
            ty = ST_KEYWORD;
        }
        if token.kind == mikasa_syntax::tokenizer::kind::TokenKind::Identifier
            && ty == ST_VARIABLE
            && contract_introducer(&token.value)
            && next_significant(tokens, i).is_some_and(|next| {
                next.kind == mikasa_syntax::tokenizer::kind::TokenKind::BraceStart
            })
        {
            ty = ST_KEYWORD;
        }
        if token.kind == mikasa_syntax::tokenizer::kind::TokenKind::Identifier
            && ty == ST_VARIABLE
            && tokens
                .iter()
                .skip(i + 1)
                .find(|(next, _)| {
                    next.kind != mikasa_syntax::tokenizer::kind::TokenKind::Whitespace
                })
                .is_some_and(|(next, _)| {
                    matches!(
                        next.kind,
                        mikasa_syntax::tokenizer::kind::TokenKind::ParenthesesStart
                            | mikasa_syntax::tokenizer::kind::TokenKind::ParametersStart
                    )
                })
        {
            ty = ST_FUNCTION;
        }
        if line < prev_line || (line == prev_line && col < prev_col) {
            continue;
        }
        let delta_line = line - prev_line;
        let delta_start = if delta_line == 0 { col - prev_col } else { col };
        out.push(SemanticToken {
            delta_line,
            delta_start,
            length: end_col - col,
            token_type: ty,
            token_modifiers_bitset: 0,
        });
        prev_line = line;
        prev_col = col;
    }
    crate::sql::encode(source, &crate::sql::highlight(doc), &mut out);
    out
}

static CSTD_FNS: Lazy<Vec<CstdFn>> = Lazy::new(|| {
    let parsed = mikasa_syntax::ast::parse(CSTD_SOURCE);
    parsed
        .nodes
        .into_iter()
        .filter_map(|n| match n {
            AstNode::Function {
                name,
                params,
                return_type,
                ..
            } => Some(CstdFn {
                signature: format_signature(&name, &params, return_type.as_deref()),
                name,
                params,
            }),
            _ => None,
        })
        .collect()
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn property_wrapper_completion_reports_arguments_and_targets() {
        let docs = DocumentMap::default();
        let doc = docs.open(
            Url::parse("file:///wrappers.mika").unwrap(),
            "@propertyWrapper(field)\nfunc int AddOffset(value: int, offset: int) { return value+offset }\nstruct Form {\n @Add\n age: int\n}\n".into(),
            1,
        );
        let items = wrapper_completions(&doc, Position::new(3, 5)).unwrap();
        let item = items.iter().find(|i| i.label == "@AddOffset").unwrap();
        assert!(item.detail.as_deref().unwrap().contains("offset"));
        assert!(item.detail.as_deref().unwrap().contains("field"));
        assert!(doc.parsed().nodes.iter().any(|i|matches!(i,AstNode::Struct{name,fields,..} if name=="Form" && fields.iter().any(|f|f.name=="age"))));
    }

    #[test]
    fn named_alias_catalog_hover_and_completion() {
        let docs = DocumentMap::default();
        let doc = docs.open(
            Url::parse("file:///alias.mika").unwrap(),
            "import { min as smaller, max } from @cmp\nfunc main() { smaller(2, 3) }\n".into(),
            1,
        );
        let (module, symbol) = imported_symbol(&doc, "smaller", None).unwrap();
        assert_eq!(module, "@cmp");
        assert_eq!(symbol.name, "min");
        assert!(imported_symbol(&doc, "min", None).is_none());
        let item = aliased_symbol_completion(module, symbol, "smaller");
        assert_eq!(item.label, "smaller");
        assert!(item.insert_text.as_deref().unwrap().starts_with("smaller("));
        assert!(source_diagnostics(&doc, None)
            .iter()
            .all(|d| d.severity != Some(DiagnosticSeverity::ERROR)));
    }

    #[test]
    fn semantic_tokens_use_utf16_and_mark_calls() {
        let docs = DocumentMap::default();
        let doc = docs.open(
            Url::parse("file:///x.mika").unwrap(),
            "println(\"😀\")".into(),
            1,
        );
        let tokens = semantic_tokens(&doc);
        assert!(tokens.iter().any(|t| t.token_type == ST_FUNCTION));
        assert!(
            tokens
                .iter()
                .any(|t| t.token_type == ST_STRING && t.length == 4),
            "{tokens:?}"
        );
    }

    #[test]
    fn semantic_ranges_use_exact_spans_with_bom_comments_crlf_and_interpolation() {
        let docs = DocumentMap::default();
        let doc = docs.open(
            Url::parse("file:///ranges.mika").unwrap(),
            "\u{feff}/* 😀 fake */ func main() {\r\n    println(\"😀 ${1}\")\r\n}\r\n".into(),
            1,
        );
        let mut line = 0;
        let mut col = 0;
        let mut found_func = false;
        let mut found_interpolated = false;
        for token in semantic_tokens(&doc) {
            line += token.delta_line;
            col = if token.delta_line == 0 {
                col + token.delta_start
            } else {
                token.delta_start
            };
            if token.token_type == ST_KEYWORD && token.length == 4 && line == 0 {
                assert_eq!(col, "\u{feff}/* 😀 fake */ ".encode_utf16().count() as u32);
                found_func = true;
            }
            if token.token_type == ST_STRING && line == 1 {
                assert_eq!(col, 12);
                assert_eq!(token.length, "\"😀 ${1}\"".encode_utf16().count() as u32);
                found_interpolated = true;
            }
        }
        assert!(found_func && found_interpolated);
    }

    #[test]
    fn lookup_uses_utf16_after_astral_characters() {
        let rope = ropey::Rope::from_str("println!(\"😀\", target)\r\n");
        assert_eq!(
            word_at(&rope, Position::new(0, 16)).as_deref(),
            Some("target")
        );
        assert_eq!(
            call_context_at(&rope, Position::new(0, 16)),
            Some(("println".into(), 1))
        );
        assert_eq!(
            position_to_byte(&rope, Position::new(0, 14)),
            Some("println!(\"😀\",".len())
        );
    }
}

#[cfg(test)]
mod config_diagnostics_tests {
    use super::*;

    fn diagnostics(text: &str) -> Vec<Diagnostic> {
        let docs = DocumentMap::default();
        let uri = Url::parse("file:///a.mika").unwrap();
        docs.open(uri.clone(), text.to_string(), 1);
        let doc = docs.get(&uri).unwrap();
        source_diagnostics(&doc, None)
    }

    #[test]
    fn library_alias_sources_have_no_false_diagnostics() {
        let source = r#"import js from @json
import fs from @fs
static mut LIST: Option<int> = None
pub func json guard(rule: (string, bool)) {
    LIST = Some(fs.read("x").len())
    label = fs.read("y")
    shown = format!("{label}")
    assert shown == shown
    return json { "term": rule.0, "block": rule.1, "shown": shown }
}
test "guard" {
    assert js.stringify(js.object()) == "{}"
}
"#;
        let ds = diagnostics(source);
        assert!(ds.is_empty(), "{ds:?}");
    }

    #[test]
    fn colon_module_access_is_reported_and_fixed() {
        let source = "import js from @json\nfunc void main() {\n    data = js::parse(\"{}\")\n}\n";
        let ds = diagnostics(source);
        assert!(
            ds.iter().any(|d| d.message.contains("write `js.parse`")),
            "{ds:?}"
        );
        let docs = DocumentMap::default();
        let uri = Url::parse("file:///a.mika").unwrap();
        docs.open(uri.clone(), source.to_string(), 1);
        let doc = docs.get(&uri).unwrap();
        let range = Range::new(Position::new(2, 12), Position::new(2, 12));
        let actions = code_actions(&doc, &uri, range);
        let CodeActionOrCommand::CodeAction(action) = &actions[0] else {
            panic!("expected a code action");
        };
        let edits = &action.edit.as_ref().unwrap().changes.as_ref().unwrap()[&uri];
        assert_eq!(edits[0].new_text, ".");
        assert_eq!(
            edits[0].range,
            Range::new(Position::new(2, 13), Position::new(2, 15))
        );
    }

    #[test]
    fn library_alias_completes_its_members() {
        let docs = DocumentMap::default();
        let uri = Url::parse("file:///a.mika").unwrap();
        docs.open(
            uri.clone(),
            "import js from @json\nfunc void main() {\n    data = js.\n}\n".to_string(),
            1,
        );
        let doc = docs.get(&uri).unwrap();
        let items = completion_items(
            &doc,
            &uri,
            Position::new(2, 14),
            ConfigTarget::host("rust"),
            ".",
        )
        .unwrap()
        .unwrap();
        assert!(items.iter().any(|i| i.label == "parse"));
    }
    #[test]
    fn mui_markup_is_left_to_the_mui_server() {
        let ds = diagnostics(
            "App() {\n  background: #0d141f\n}\n\nview Main() {\n  mut n = signal(0)\n  Text(text: n)\n}\n\nfunc int check() {\n  return missing\n}\n",
        );
        assert_eq!(ds.len(), 1, "{ds:?}");
        assert!(ds[0].message.contains("missing"), "{ds:?}");
        assert_eq!(ds[0].range.start.line, 10);
    }

    #[test]
    fn editor_skips_dormant_imports_but_reports_active_missing_import() {
        let ds = diagnostics(concat!(
            "#[config(backend = \"vm\")]\n",
            "import { inactive } from absent_vm_lib\n",
            "#[config(backend = \"rust\")]\n",
            "import { active } from absent_rust_lib\n",
            "func main() {}\n",
        ));
        assert!(!ds.iter().any(|d| d.message.contains("absent_vm_lib")));
        let active = ds
            .iter()
            .find(|d| d.message.contains("absent_rust_lib"))
            .unwrap();
        assert_eq!(active.range.start.line, 3);
    }

    #[test]
    fn malformed_config_reports_at_attribute_without_opening_import() {
        let ds = diagnostics(concat!(
            "// 😀\r\n",
            "#[config(not(windows, unix))]\r\n",
            "import { unused } from missing\r\n",
        ));
        assert_eq!(ds.len(), 1);
        assert_eq!(ds[0].range.start, Position::new(1, 0));
        assert_eq!(ds[0].severity, Some(DiagnosticSeverity::ERROR));
    }

    #[test]
    fn editor_comptime_assertions_use_original_source_spans() {
        let good = diagnostics(
            "comptime_const(N,4)\ncomptime_assert(N==4)\nfunc main(){println(comptime(N))}",
        );
        assert!(
            !good
                .iter()
                .any(|d| d.severity == Some(DiagnosticSeverity::ERROR)),
            "{good:?}"
        );
        let bad = diagnostics(
            "// metadata contract\r\ncomptime_assert(false, \"wrong fields\")\r\nfunc main(){}",
        );
        let error = bad
            .iter()
            .find(|d| d.message.contains("wrong fields"))
            .expect("compile-time assertion diagnostic");
        assert_eq!(error.range.start, Position::new(1, 0));
        assert_eq!(error.severity, Some(DiagnosticSeverity::ERROR));
    }

    #[test]
    fn malformed_capability_reports_at_its_attribute() {
        let ds = diagnostics(concat!(
            "// annotated function\n",
            "#[needs(unrecognized_capability)]\n",
            "func quiet() {}\n",
        ));
        assert_eq!(ds.len(), 1);
        assert_eq!(ds[0].range.start.line, 1);
        assert!(ds[0].message.contains("unrecognized_capability"));
    }

    #[test]
    fn js_export_annotations_are_checked_at_source_spans() {
        let good = diagnostics(
            "#[js.export(\"plus\")]\n#[needs()]\nfunc int add(a:int,b:int){return a+b}\n",
        );
        assert!(
            !good
                .iter()
                .any(|d| d.severity == Some(DiagnosticSeverity::ERROR)),
            "{good:?}"
        );
        let bad =
            diagnostics("// metadata\n#[js.export(123)]\n#[needs()]\nfunc int f(){return 1}\n");
        let error = bad
            .iter()
            .find(|d| d.message.contains("expected #[js.export]"))
            .expect("export diagnostic");
        assert_eq!(error.range.start.line, 1);
        assert_eq!(error.severity, Some(DiagnosticSeverity::ERROR));
    }
}

#[cfg(test)]
mod system_target_tests {
    use super::*;
    #[test]
    fn editor_target_selects_cross_target_and_preserves_default() {
        assert_eq!(editor_target(None).unwrap(), ConfigTarget::host("rust"));
        let options =
            serde_json::json!({"mikasaTarget":{"os":"ios","arch":"aarch64","backend":"vm"}});
        assert_eq!(
            editor_target(Some(&options)).unwrap(),
            ConfigTarget::new("ios", "aarch64", "unix", "vm")
        );
        assert!(editor_target(Some(&serde_json::json!({"mikasaTarget":{"os":"bad"}}))).is_err());
    }
    #[test]
    fn system_catalog_and_editor_availability_match() {
        let lib = builtin_catalog::get("@system").unwrap();
        for name in [
            "system_page_size",
            "system_thread_id",
            "win32_allocation_granularity",
            "win32_processor_architecture",
            "win32_tick_count_ms",
            "macos_machine_into",
            "ios_machine_into",
            "android_sdk_int",
            "linux_uid",
            "linux_gid",
            "win32_qpc_ticks",
            "win32_qpc_frequency",
            "win32_total_physical_memory",
            "win32_available_physical_memory",
            "linux_effective_uid",
            "linux_effective_gid",
            "linux_boottime_ns",
            "linux_load_1m_milli",
            "linux_load_5m_milli",
            "linux_load_15m_milli",
            "apple_physical_memory",
            "apple_logical_cpu_count",
            "apple_physical_cpu_count",
            "apple_uptime_raw_ns",
            "android_boottime_ns",
            "android_uid",
            "android_release_into",
            "android_abi_into",
        ] {
            let symbol = lib
                .symbols
                .get(name)
                .unwrap_or_else(|| panic!("missing service export {name}"));
            let targets = system_targets("@system", name).unwrap();
            let mut completion = symbol_completion("@system", symbol, false);
            describe_target_completion(
                &mut completion,
                "@system",
                name,
                ConfigTarget::new("windows", "x86_64", "windows", "native"),
            );
            let detail = completion.detail.unwrap();
            assert!(detail.contains(&targets.join(", ")));
            assert!(detail.contains(if targets.contains(&"windows") {
                "available on selected OS windows"
            } else {
                "unsupported on selected OS windows"
            }));
            let hover = symbol_markdown("@system", symbol);
            assert!(hover.contains(&targets.join(", ")));
            assert!(hover.contains("Unsupported (-11)"));
        }
    }
    #[test]
    fn system_facade_static_guard_and_completion() {
        let source = concat!(
            "import { System as Host, Win32 as Win, MacOS as Mac, IOS, Linux, Android } from @system\n",
            "func main() {\n",
            "  if Host::is_windows() { println(Win::qpc_ticks()) }\n",
            "  if !Win::supported() { println(Linux::uid()) }\n",
            "  if Host::abi_id() != 2 { println(Mac::machine()) }\n",
            "  println(IOS::physical_memory())\n",
            "  println(Android::release())\n",
            "}\n"
        );
        let docs = DocumentMap::default();
        let uri = Url::parse("file:///facade.mika").unwrap();
        let doc = docs.open(uri, source.into(), 1);
        let linux = ConfigTarget::new("linux", "x86_64", "unix", "native");
        let warnings = source_diagnostics_for_target(&doc, None, linux);
        let wrong: Vec<_> = warnings
            .iter()
            .filter(|d| d.message.contains("selected target is linux"))
            .map(|d| (d.range.start.line, d.message.as_str()))
            .collect();
        assert_eq!(
            wrong.iter().map(|(line, _)| *line).collect::<Vec<_>>(),
            vec![4, 5, 6],
            "{warnings:?}"
        );
        assert!(wrong[0].1.contains("empty string"));
        assert!(wrong[1].1.contains("Unsupported (-11)"));
        assert!(wrong[2].1.contains("empty string"));
        let items = static_members_of(&doc, "Win", linux).expect("Win32 alias class");
        let qpc = items.iter().find(|item| item.label == "qpc_ticks").unwrap();
        assert!(qpc
            .detail
            .as_ref()
            .unwrap()
            .contains("unsupported on selected OS linux"));
        let supported = items.iter().find(|item| item.label == "supported").unwrap();
        assert!(!supported.detail.as_ref().unwrap().contains("unsupported"));
        let lib = builtin_catalog::get("@system").unwrap();
        for class_name in ["Win32", "Linux", "MacOS", "IOS", "Android"] {
            let class = lib.classes.get(class_name).unwrap();
            for (name, method) in &class.methods {
                if name == "supported" {
                    continue;
                }
                let targets = system_method_targets(class_name, name)
                    .unwrap_or_else(|| panic!("missing target metadata {class_name}::{name}"));
                let hover = managed_method_markdown("@system", class_name, method);
                assert!(hover.contains(&targets.join(", ")));
            }
        }
    }
    #[test]
    fn system_calls_are_target_checked_and_runtime_guarded() {
        assert_eq!(system_targets("@os", "linux_uid"), Some(&["linux"][..]));
        assert_eq!(
            system_targets("@system", "apple_physical_memory"),
            Some(&["macos", "ios"][..])
        );
        assert_eq!(system_targets("@math", "linux_uid"), None);
        let source = concat!(
            "#[config(target_os = \"linux\")]\nimport { linux_uid as uid } from @system\n",
            "import { system_abi_id as abi, win32_tick_count_ms as tick } from @os\n",
            "func main() {\n",
            "  if abi() == 1 { println(tick()) }\n",
            "  println(tick())\n",
            "}\n",
            "func shadow(abi: int) { if abi == 1 { println(tick()) } }\n",
            "#[config(target_os = \"linux\")]\nfunc a() { println(uid()) }\n"
        );
        let docs = DocumentMap::default();
        let uri = Url::parse("file:///system.mika").unwrap();
        let doc = docs.open(uri, source.into(), 1);
        let linux = source_diagnostics_for_target(
            &doc,
            None,
            ConfigTarget::new("linux", "x86_64", "unix", "native"),
        );
        let lines: Vec<_> = linux
            .iter()
            .filter(|d| d.message.contains("selected target is linux"))
            .map(|d| d.range.start.line)
            .collect();
        assert_eq!(lines, vec![5, 7], "{linux:?}");
        let windows = source_diagnostics_for_target(
            &doc,
            None,
            ConfigTarget::new("windows", "x86_64", "windows", "native"),
        );
        assert!(!windows
            .iter()
            .any(|d| d.message.contains("selected target is windows")));
    }
}

#[cfg(test)]
mod visibility_editor_tests {
    use super::*;
    #[test]
    fn unsupported_member_visibility_is_reported() {
        let docs = DocumentMap::default();
        let root = std::env::temp_dir().join(format!(
            "mikasa-visibility-member-lsp-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let path = root.join("main.mika");
        let source = "pub class Counter {\n  private int hidden() { return 9 }\n}\n";
        std::fs::write(&path, source).unwrap();
        let uri = Url::from_file_path(&path).unwrap();
        let doc = docs.open(uri, source.into(), 1);
        let target = ConfigTarget::host("rust");
        let message = mikasa_syntax::visibility::MEMBER_VISIBILITY_ERROR;
        let ds = source_diagnostics_with_importer(&doc, Some(&root), Some(&path), target);
        assert!(
            ds.iter()
                .any(|d| d.message == message && d.range.start == Position::new(1, 2)),
            "{ds:?}"
        );
    }
    #[test]
    fn private_is_highlighted_only_as_declaration_modifier() {
        let docs = DocumentMap::default();
        let uri = Url::parse("file:///visibility.mika").unwrap();
        let doc = docs.open(
            uri,
            "private func hidden() {}\nfunc f() { private = 1 }\n".into(),
            1,
        );
        let tokens = semantic_tokens(&doc);
        let mut line = 0;
        let mut column = 0;
        let mut declaration = None;
        let mut variable = None;
        for token in tokens {
            if token.delta_line > 0 {
                line += token.delta_line;
                column = token.delta_start;
            } else {
                column += token.delta_start;
            }
            if line == 0 && column == 0 {
                declaration = Some(token.token_type);
            }
            if line == 1 && column == 11 {
                variable = Some(token.token_type);
            }
        }
        assert_eq!(declaration, Some(ST_KEYWORD));
        assert_eq!(variable, Some(ST_VARIABLE));
    }
    #[test]
    fn local_private_and_crate_visibility_diagnostics_and_completion() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "mikasa-lsp-visibility-{}-{unique}",
            std::process::id()
        ));
        let other = root.join("foreign");
        std::fs::create_dir_all(&other).unwrap();
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        std::fs::write(root.join("properties.kson"), "").unwrap();
        std::fs::write(other.join("properties.kson"), "").unwrap();
        let source = "pub func int exposed() { return 1 }\npub(crate) func int internal() { return 2 }\nprivate func int hidden() { return 3 }\nfunc int defaulted() { return 4 }\n";
        std::fs::write(root.join("helpers.mika"), source).unwrap();
        std::fs::write(other.join("helpers.mika"), source).unwrap();
        let entry = root.join("entry.mika");
        let input = "import { exposed, internal, hidden, defaulted, missing } from helpers\nimport { internal as foreign } from \"./foreign/helpers.mika\"\nfunc main() {}\n";
        std::fs::write(&entry, input).unwrap();
        let docs = DocumentMap::default();
        let uri = Url::from_file_path(&entry).unwrap();
        let doc = docs.open(uri, input.into(), 1);
        let target = ConfigTarget::host("vm");
        let ds = source_diagnostics_with_importer(&doc, Some(&root), Some(&entry), target);
        assert!(
            ds.iter()
                .any(|d| d.message.contains("`hidden` is explicitly private")),
            "{ds:?}"
        );
        assert!(
            ds.iter()
                .any(|d| d.message.contains("`defaulted` is private by default")),
            "{ds:?}"
        );
        assert!(ds.iter().any(|d| d.message.contains("`internal` is crate-local") && d.range.start.line == 1), "{ds:?}");
        assert!(!ds
            .iter()
            .any(|d| d.message.contains("cannot be imported here")
                && d.message.contains("`exposed`")));
        assert!(
            ds.iter().any(|d| d
                .message
                .contains("does not declare imported name `missing`")),
            "{ds:?}"
        );
        let items = import_completions(&doc, Position::new(0, 10), target, Some(&entry)).unwrap();
        let names: Vec<_> = items.iter().map(|it| it.label.as_str()).collect();
        assert_eq!(names, vec!["exposed", "internal"]);
        let items = import_completions(&doc, Position::new(1, 10), target, Some(&entry)).unwrap();
        assert_eq!(
            items.iter().map(|it| it.label.as_str()).collect::<Vec<_>>(),
            vec!["exposed"]
        );
    }

    #[test]
    fn deprecated_usage_tags_and_member_completion() {
        let source = r#"@deprecated("use next") func int legacy() { return 1 }
class Test { @deprecated("new field") old: int; new_value: int; }
func main() {
  t = Test { old: 1, new_value: 2 }
  println(legacy())
  println(t.old)
}
"#;
        let docs = DocumentMap::default();
        let uri = Url::parse("file:///deprecated.mika").unwrap();
        docs.open(uri.clone(), source.into(), 1);
        let doc = docs.get(&uri).unwrap();
        let ds = source_diagnostics(&doc, None);
        let marked = ds
            .iter()
            .filter(|d| {
                d.tags
                    .as_ref()
                    .is_some_and(|tags| tags.contains(&DiagnosticTag::DEPRECATED))
            })
            .collect::<Vec<_>>();
        assert_eq!(marked.len(), 3, "{ds:?}");
        assert!(marked
            .iter()
            .any(|d| d.message.contains("use next") && d.range.start.line == 4));
        let members = members_of(&doc, &Receiver::Plain("t".into()), Position::new(5, 12)).unwrap();
        let old = members
            .iter()
            .find(|item| item.label == "old")
            .unwrap_or_else(|| panic!("{members:?}"));
        assert_eq!(old.tags, Some(vec![CompletionItemTag::DEPRECATED]));
        assert!(members
            .iter()
            .find(|item| item.label == "new_value")
            .unwrap()
            .tags
            .is_none());
    }
}

#[cfg(test)]
mod editor_help_tests {
    use super::*;

    fn open(text: &str) -> (Url, Arc<Document>) {
        let uri = Url::parse("file:///C:/help/editor.mika").unwrap();
        let doc = DocumentMap::default().open(uri.clone(), text.into(), 1);
        (uri, doc)
    }

    #[test]
    fn locals_members_and_comments_are_understood() {
        let source = "import { Buffer } from @buffer\nimport { SystemTime } from @time\n\n// The bytes of `s`.\npub func Vec<int> text_bytes(s: &str) {\n    mut out = []\n    mut i = 0\n    while i < s.byte_len() {\n        out.push(s.byte_at(i))\n        i = i + 1\n    }\n    count = out.len()\n    data = Buffer::alloc(count)\n    if count > 0 {\n        data.free()\n    }\n    now = SystemTime::now()\n    since = now.since_epoch()\n    return out\n}\n";
        let (uri, doc) = open(source);
        let at = |line, character| Position::new(line, character);
        let items = completion_items(&doc, &uri, at(8, 30), ConfigTarget::host("rust"), "")
            .unwrap()
            .unwrap();
        for label in ["s", "out", "i", "text_bytes", "Buffer", "int"] {
            assert!(items.iter().any(|i| i.label == label), "{label}");
        }
        assert_eq!(
            infer_variable_type(&doc, "out", at(8, 10)).as_deref(),
            Some("Vec")
        );
        assert_eq!(
            infer_variable_type(&doc, "count", at(12, 20)).as_deref(),
            Some("int")
        );
        assert!(member_hover(&doc, at(7, 18), "byte_len").is_some());
        let members = members_of(&doc, &Receiver::Plain("data".into()), at(14, 13)).unwrap();
        assert!(members.iter().any(|i| i.label == "length"));
        let now = members_of(&doc, &Receiver::Plain("now".into()), at(17, 17)).unwrap();
        assert!(now.iter().any(|i| i.label == "since_epoch"));
        let statics = static_members_of(&doc, "SystemTime", ConfigTarget::host("rust")).unwrap();
        assert!(statics.iter().any(|i| i.label == "now"));
        let node = declaration(&doc.parsed().nodes, "text_bytes").unwrap();
        assert!(declaration_markdown(&doc, node).contains("The bytes of `s`."));
        let found = definition(&doc, &uri, at(7, 10), "i").unwrap();
        assert_eq!(found.range.start.line, 6);
    }
}
