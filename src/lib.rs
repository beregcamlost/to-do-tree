use zed_extension_api::{self as zed, serde_json, Command, LanguageServerId, Result, Worktree};

const SERVER_BINARY: &str = "todo-tree-server";

struct TodoTreeExtension;

impl zed::Extension for TodoTreeExtension {
    fn new() -> Self {
        TodoTreeExtension
    }

    fn language_server_command(
        &mut self,
        _language_server_id: &LanguageServerId,
        worktree: &Worktree,
    ) -> Result<Command> {
        let binary_path = worktree.which(SERVER_BINARY).ok_or_else(|| {
            format!(
                "{SERVER_BINARY} not found on $PATH. \
                 Install it with: cd ~/to-do-tree/server && cargo install --path ."
            )
        })?;

        Ok(Command {
            command: binary_path,
            args: vec![
                "--worktree".to_string(),
                worktree.root_path().to_string(),
            ],
            env: vec![],
        })
    }

    fn language_server_initialization_options(
        &mut self,
        _language_server_id: &LanguageServerId,
        _worktree: &Worktree,
    ) -> Result<Option<serde_json::Value>> {
        Ok(Some(serde_json::json!({
            "tags": ["TODO", "FIXME", "BUG", "HACK", "XXX", "NOTE", "WARN", "PERF", "SAFETY", "REVIEW"],
            "diagnosticSeverity": "hint",
        })))
    }
}

zed::register_extension!(TodoTreeExtension);
