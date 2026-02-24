mod lsp;
mod scanner;

use clap::Parser;
use tower_lsp::{LspService, Server};

#[derive(Parser)]
#[command(name = "todo-tree-server", about = "LSP server for TODO/FIXME scanning")]
struct Cli {
    /// Workspace root path (passed by extension)
    #[arg(long)]
    worktree: Option<String>,

    /// Enable debug logging
    #[arg(long)]
    debug: bool,
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();

    let filter = if cli.debug {
        "todo_tree_server=debug,tower_lsp=debug"
    } else {
        "todo_tree_server=info,tower_lsp=warn"
    };

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| filter.into()),
        )
        .with_writer(std::io::stderr)
        .init();

    tracing::info!("todo-tree-server starting");

    let stdin = tokio::io::stdin();
    let stdout = tokio::io::stdout();

    let (service, socket) = LspService::new(lsp::TodoTreeServer::new);
    Server::new(stdin, stdout, socket).serve(service).await;
}
