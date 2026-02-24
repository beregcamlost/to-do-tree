use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use dashmap::DashMap;
use serde::Deserialize;
use tokio::sync::RwLock;
use tower_lsp::jsonrpc::Result;
use tower_lsp::lsp_types::*;
use tower_lsp::{Client, LanguageServer};

use crate::scanner::{Scanner, TodoItem};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InitOptions {
    #[serde(default = "default_tags")]
    tags: Vec<String>,
    #[serde(default = "default_severity")]
    diagnostic_severity: String,
}

fn default_tags() -> Vec<String> {
    vec![
        "TODO".into(),
        "FIXME".into(),
        "BUG".into(),
        "HACK".into(),
        "XXX".into(),
        "NOTE".into(),
        "WARN".into(),
        "PERF".into(),
        "SAFETY".into(),
        "REVIEW".into(),
    ]
}

fn default_severity() -> String {
    "hint".into()
}

fn parse_severity(s: &str) -> DiagnosticSeverity {
    match s.to_lowercase().as_str() {
        "error" => DiagnosticSeverity::ERROR,
        "warning" | "warn" => DiagnosticSeverity::WARNING,
        "info" | "information" => DiagnosticSeverity::INFORMATION,
        _ => DiagnosticSeverity::HINT,
    }
}

pub struct TodoTreeServer {
    client: Client,
    scanner: Arc<RwLock<Option<Scanner>>>,
    workspace_root: Arc<RwLock<Option<PathBuf>>>,
    severity: Arc<RwLock<DiagnosticSeverity>>,
    /// Cached TODO items per file URI (all workspace files)
    file_cache: Arc<DashMap<Url, Vec<TodoItem>>>,
    /// Currently open file URIs (only publish diagnostics for these)
    open_files: Arc<RwLock<HashSet<Url>>>,
}

impl TodoTreeServer {
    pub fn new(client: Client) -> Self {
        Self {
            client,
            scanner: Arc::new(RwLock::new(None)),
            workspace_root: Arc::new(RwLock::new(None)),
            severity: Arc::new(RwLock::new(DiagnosticSeverity::HINT)),
            file_cache: Arc::new(DashMap::new()),
            open_files: Arc::new(RwLock::new(HashSet::new())),
        }
    }

    /// Scan a single file from disk, update cache, publish.
    async fn scan_file_and_publish(&self, uri: &Url) {
        let scanner = self.scanner.read().await;
        let scanner = match scanner.as_ref() {
            Some(s) => s,
            None => return,
        };

        let path = match uri.to_file_path() {
            Ok(p) => p,
            Err(_) => return,
        };

        let items = scanner.scan_file(&path);
        self.file_cache.insert(uri.clone(), items.clone());
        self.publish_diagnostics_for(uri, &items).await;
    }

    /// Scan content from buffer, update cache, publish.
    async fn scan_content_and_publish(&self, uri: &Url, content: &str) {
        let scanner = self.scanner.read().await;
        let scanner = match scanner.as_ref() {
            Some(s) => s,
            None => return,
        };

        let path = match uri.to_file_path() {
            Ok(p) => p,
            Err(_) => return,
        };

        let items = scanner.scan_content(&path, content);
        self.file_cache.insert(uri.clone(), items.clone());
        self.publish_diagnostics_for(uri, &items).await;
    }

    async fn publish_diagnostics_for(&self, uri: &Url, items: &[TodoItem]) {
        let severity = *self.severity.read().await;
        let diagnostics: Vec<Diagnostic> = items.iter().map(|item| make_diagnostic(item, severity)).collect();
        self.client
            .publish_diagnostics(uri.clone(), diagnostics, None)
            .await;
    }

    fn collect_all_items(&self) -> Vec<TodoItem> {
        self.file_cache
            .iter()
            .flat_map(|entry| entry.value().clone())
            .collect()
    }
}

#[tower_lsp::async_trait]
impl LanguageServer for TodoTreeServer {
    async fn initialize(&self, params: InitializeParams) -> Result<InitializeResult> {
        let options: InitOptions = params
            .initialization_options
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or(InitOptions {
                tags: default_tags(),
                diagnostic_severity: default_severity(),
            });

        *self.scanner.write().await = Some(Scanner::new(&options.tags));
        *self.severity.write().await = parse_severity(&options.diagnostic_severity);

        if let Some(root_uri) = params.root_uri {
            if let Ok(path) = root_uri.to_file_path() {
                *self.workspace_root.write().await = Some(path);
            }
        }

        Ok(InitializeResult {
            capabilities: ServerCapabilities {
                text_document_sync: Some(TextDocumentSyncCapability::Options(
                    TextDocumentSyncOptions {
                        open_close: Some(true),
                        change: Some(TextDocumentSyncKind::NONE),
                        save: Some(TextDocumentSyncSaveOptions::SaveOptions(SaveOptions {
                            include_text: Some(true),
                        })),
                        ..Default::default()
                    },
                )),
                workspace_symbol_provider: Some(OneOf::Left(true)),
                document_symbol_provider: Some(OneOf::Left(true)),
                ..Default::default()
            },
            ..Default::default()
        })
    }

    async fn initialized(&self, _: InitializedParams) {
        tracing::info!("todo-tree-server initialized, spawning workspace scan...");

        // Spawn scan in background so we don't block the LSP message loop.
        // If we block here, Zed thinks the server is dead and kills it.
        let scanner = self.scanner.clone();
        let root = self.workspace_root.clone();
        let file_cache = self.file_cache.clone();
        let open_files = self.open_files.clone();
        let client = self.client.clone();
        let severity = self.severity.clone();

        tokio::spawn(async move {
            let scanner_guard = scanner.read().await;
            let root_guard = root.read().await;

            let (scanner_ref, root_ref) = match (scanner_guard.as_ref(), root_guard.as_ref()) {
                (Some(s), Some(r)) => (s, r),
                _ => return,
            };

            let items = scanner_ref.scan_workspace(root_ref);

            let mut by_file: HashMap<PathBuf, Vec<TodoItem>> = HashMap::new();
            for item in items {
                by_file.entry(item.path.clone()).or_default().push(item);
            }

            file_cache.clear();
            for (path, file_items) in by_file {
                if let Ok(uri) = Url::from_file_path(&path) {
                    file_cache.insert(uri, file_items);
                }
            }

            tracing::info!("workspace scan complete, {} files cached", file_cache.len());

            // Publish diagnostics for any files already open
            let sev = *severity.read().await;
            let open = open_files.read().await;
            for uri in open.iter() {
                let items = file_cache
                    .get(uri)
                    .map(|e| e.value().clone())
                    .unwrap_or_default();
                let diagnostics: Vec<Diagnostic> = items
                    .iter()
                    .map(|item| make_diagnostic(item, sev))
                    .collect();
                client.publish_diagnostics(uri.clone(), diagnostics, None).await;
            }
        });
    }

    async fn shutdown(&self) -> Result<()> {
        Ok(())
    }

    async fn did_open(&self, params: DidOpenTextDocumentParams) {
        let uri = params.text_document.uri.clone();

        // Track as open
        self.open_files.write().await.insert(uri.clone());

        // Scan from buffer content and publish immediately
        self.scan_content_and_publish(&uri, &params.text_document.text)
            .await;
    }

    // No didChange handler — scan only on open/save to avoid lag

    async fn did_save(&self, params: DidSaveTextDocumentParams) {
        if let Some(text) = params.text {
            self.scan_content_and_publish(&params.text_document.uri, &text)
                .await;
        } else {
            self.scan_file_and_publish(&params.text_document.uri).await;
        }
    }

    async fn did_close(&self, params: DidCloseTextDocumentParams) {
        // Remove from open set but keep cache for workspace symbols
        self.open_files
            .write()
            .await
            .remove(&params.text_document.uri);
    }

    async fn symbol(
        &self,
        params: WorkspaceSymbolParams,
    ) -> Result<Option<Vec<SymbolInformation>>> {
        let query = params.query.to_lowercase();
        let items = self.collect_all_items();
        let root = self.workspace_root.read().await;

        let symbols: Vec<SymbolInformation> = items
            .iter()
            .filter(|item| {
                query.is_empty()
                    || item.text.to_lowercase().contains(&query)
                    || item.tag.to_lowercase().contains(&query)
            })
            .filter_map(|item| {
                let uri = Url::from_file_path(&item.path).ok()?;
                let container = root.as_ref().and_then(|r| {
                    item.path
                        .strip_prefix(r)
                        .ok()
                        .map(|p| p.display().to_string())
                });

                #[allow(deprecated)]
                Some(SymbolInformation {
                    name: item.text.clone(),
                    kind: tag_to_symbol_kind(&item.tag),
                    tags: None,
                    deprecated: None,
                    location: Location {
                        uri,
                        range: Range {
                            start: Position {
                                line: item.line,
                                character: item.col_start,
                            },
                            end: Position {
                                line: item.line,
                                character: item.col_end,
                            },
                        },
                    },
                    container_name: container,
                })
            })
            .collect();

        Ok(Some(symbols))
    }

    async fn document_symbol(
        &self,
        params: DocumentSymbolParams,
    ) -> Result<Option<DocumentSymbolResponse>> {
        let uri = &params.text_document.uri;

        let items = self
            .file_cache
            .get(uri)
            .map(|entry| entry.value().clone())
            .unwrap_or_default();

        let symbols: Vec<DocumentSymbol> = items
            .iter()
            .map(|item| {
                #[allow(deprecated)]
                DocumentSymbol {
                    name: item.text.clone(),
                    detail: Some(item.tag.clone()),
                    kind: tag_to_symbol_kind(&item.tag),
                    tags: None,
                    deprecated: None,
                    range: Range {
                        start: Position {
                            line: item.line,
                            character: 0,
                        },
                        end: Position {
                            line: item.line,
                            character: item.full_line.len() as u32,
                        },
                    },
                    selection_range: Range {
                        start: Position {
                            line: item.line,
                            character: item.col_start,
                        },
                        end: Position {
                            line: item.line,
                            character: item.col_end,
                        },
                    },
                    children: None,
                }
            })
            .collect();

        Ok(Some(DocumentSymbolResponse::Nested(symbols)))
    }
}

fn make_diagnostic(item: &TodoItem, default_severity: DiagnosticSeverity) -> Diagnostic {
    // Color coding via severity (no ERROR to keep status bar clean):
    //   WARNING (yellow)  = BUG, FIXME, HACK, SAFETY, WARN
    //   INFO (blue)       = NOTE, REVIEW, PERF
    //   HINT (subtle)     = TODO, XXX
    let severity = match item.tag.as_str() {
        "BUG" | "SAFETY" | "FIXME" | "HACK" | "WARN" | "WARNING" => DiagnosticSeverity::WARNING,
        "NOTE" | "REVIEW" | "PERF" => DiagnosticSeverity::INFORMATION,
        _ => default_severity,
    };

    Diagnostic {
        range: Range {
            start: Position {
                line: item.line,
                character: item.col_start,
            },
            end: Position {
                line: item.line,
                character: item.col_end,
            },
        },
        severity: Some(severity),
        source: Some("todo-tree".into()),
        message: item.text.clone(),
        code: Some(NumberOrString::String(item.tag.clone())),
        ..Default::default()
    }
}

fn tag_to_symbol_kind(tag: &str) -> SymbolKind {
    match tag {
        "BUG" => SymbolKind::EVENT,
        "FIXME" => SymbolKind::EVENT,
        "HACK" => SymbolKind::OPERATOR,
        "NOTE" => SymbolKind::STRING,
        "PERF" => SymbolKind::NUMBER,
        "SAFETY" => SymbolKind::KEY,
        "REVIEW" => SymbolKind::INTERFACE,
        "WARN" | "WARNING" => SymbolKind::BOOLEAN,
        _ => SymbolKind::VARIABLE, // TODO, XXX, and others
    }
}
