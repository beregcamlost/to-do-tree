use std::path::{Path, PathBuf};

use ignore::WalkBuilder;
use regex::Regex;

#[derive(Debug, Clone)]
pub struct TodoItem {
    pub path: PathBuf,
    pub line: u32,
    pub col_start: u32,
    pub col_end: u32,
    pub tag: String,
    pub text: String,
    pub full_line: String,
}

pub struct Scanner {
    pattern: Regex,
    tags: Vec<String>,
}

impl Scanner {
    pub fn new(tags: &[String]) -> Self {
        let tags_pattern = tags
            .iter()
            .map(|t| regex::escape(t))
            .collect::<Vec<_>>()
            .join("|");

        // Match tag preceded by a comment marker (// # -- /* <!-- ;; %),
        // optionally followed by colon/parens and remaining text.
        // This avoids false positives in string literals and identifiers.
        let pattern = Regex::new(&format!(
            r"(?i)(?://+|/\*+|#+|--+|;+|%+|<!--)\s*({tags_pattern})\b(\([^)]*\))?:?\s*(.*)"
        ))
        .expect("invalid regex pattern");

        Self {
            pattern,
            tags: tags.to_vec(),
        }
    }

    /// Scan a single file and return all TODO items found.
    pub fn scan_file(&self, path: &Path) -> Vec<TodoItem> {
        let content = match std::fs::read_to_string(path) {
            Ok(c) => c,
            Err(_) => return vec![],
        };
        self.scan_content(path, &content)
    }

    /// Scan content string (for open buffers).
    pub fn scan_content(&self, path: &Path, content: &str) -> Vec<TodoItem> {
        let mut items = Vec::new();

        for (line_idx, line) in content.lines().enumerate() {
            if let Some(caps) = self.pattern.captures(line) {
                let tag_match = caps.get(1).unwrap();
                let tag = tag_match.as_str().to_uppercase();

                // Only accept tags that match our configured list (case-insensitive)
                if !self.tags.iter().any(|t| t.eq_ignore_ascii_case(&tag)) {
                    continue;
                }

                // Range covers from the tag to end of meaningful content
                let col_start = tag_match.start() as u32;
                let col_end = caps.get(3).map_or(tag_match.end(), |m| {
                    let trimmed_end = m.as_str().trim_end().len();
                    if trimmed_end == 0 { tag_match.end() } else { m.start() + trimmed_end }
                }) as u32;

                let text_part = caps.get(3).map_or("", |m| m.as_str()).trim();
                let display_text = if text_part.is_empty() {
                    tag.clone()
                } else {
                    format!("{tag}: {text_part}")
                };

                items.push(TodoItem {
                    path: path.to_path_buf(),
                    line: line_idx as u32,
                    col_start,
                    col_end,
                    tag,
                    text: display_text,
                    full_line: line.to_string(),
                });
            }
        }

        items
    }

    /// Scan an entire directory tree, respecting .gitignore.
    pub fn scan_workspace(&self, root: &Path) -> Vec<TodoItem> {
        let mut items = Vec::new();

        let walker = WalkBuilder::new(root)
            .hidden(true) // skip hidden files
            .git_ignore(true) // respect .gitignore
            .git_global(true)
            .git_exclude(true)
            .build();

        for entry in walker.flatten() {
            if !entry.file_type().map_or(false, |ft| ft.is_file()) {
                continue;
            }

            let path = entry.path();

            // Skip binary/non-text files by extension
            if is_binary_extension(path) {
                continue;
            }

            items.extend(self.scan_file(path));
        }

        items
    }
}

fn is_binary_extension(path: &Path) -> bool {
    const BINARY_EXTENSIONS: &[&str] = &[
        "png", "jpg", "jpeg", "gif", "bmp", "ico", "svg", "webp",
        "woff", "woff2", "ttf", "otf", "eot",
        "zip", "tar", "gz", "bz2", "xz", "7z", "rar",
        "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx",
        "exe", "dll", "so", "dylib", "bin", "o", "a",
        "mp3", "mp4", "avi", "mov", "wav", "flac", "ogg",
        "wasm", "class", "jar", "pyc", "pyo",
        "lock", "sqlite", "db",
    ];

    path.extension()
        .and_then(|ext| ext.to_str())
        .map_or(false, |ext| BINARY_EXTENSIONS.contains(&ext.to_lowercase().as_str()))
}
